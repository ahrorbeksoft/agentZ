//! Finding in the viewer (⌘F, as Zed's buffer search: Enter goes to the next match, ⇧Enter to
//! the one before, Escape closes) and jumping to a line (⌃G, as Zed's Go to Line), in one field
//! over the lines.

use std::ops::Range;

use gpui::{
    App, AppContext as _, Context, Entity, Focusable as _, KeyBinding, Subscription, Window,
};
use text_input::{TextInput, TextInputEvent};

use super::text::FileText;
use super::{FileViewer, Find, GoToLine, LineSelection};
use crate::thread_find::{FindOptions, find_query};

pub(crate) const FIND_KEY_CONTEXT: &str = "FileViewerFind";

gpui::actions!(
    file_viewer,
    [
        /// Goes to the next match.
        FindNext,
        /// Goes to the match before.
        FindPrevious,
        /// Closes the find field.
        CloseFind,
    ]
);

pub(super) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("enter", FindNext, Some(FIND_KEY_CONTEXT)),
        KeyBinding::new("shift-enter", FindPrevious, Some(FIND_KEY_CONTEXT)),
        KeyBinding::new("escape", CloseFind, Some(FIND_KEY_CONTEXT)),
    ]);
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FindMode {
    Text,
    Line,
}

pub(super) struct FindBar {
    pub mode: FindMode,
    pub query: Entity<TextInput>,
    /// Each match's line and its bytes there.
    pub matches: Vec<(usize, Range<usize>)>,
    pub current: Option<usize>,
    _subscription: Subscription,
}

impl FindBar {
    /// The current match and how many there are, or nothing without a query, as the thread's.
    pub(super) fn count(&self, query: &str) -> String {
        if query.is_empty() {
            return String::new();
        }
        let current = self.current.map_or(0, |current| current + 1);
        format!("{current}/{}", self.matches.len())
    }
}

impl FileViewer {
    pub(super) fn find(&mut self, _: &Find, window: &mut Window, cx: &mut Context<Self>) {
        self.open_find(FindMode::Text, window, cx);
    }

    pub(super) fn go_to_line_field(
        &mut self,
        _: &GoToLine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_find(FindMode::Line, window, cx);
    }

    fn open_find(&mut self, mode: FindMode, window: &mut Window, cx: &mut Context<Self>) {
        // A picture has no lines.
        if self.media.is_some() && self.text().is_none() {
            return;
        }
        self.is_preview = false;
        let placeholder = match mode {
            FindMode::Text => "Search this file…",
            FindMode::Line => "Go to line…",
        };
        let reuse = self.find.as_ref().filter(|find| find.mode == mode);
        let query = match reuse {
            Some(find) => find.query.clone(),
            None => {
                let query = cx.new(|cx| TextInput::new(placeholder, cx));
                let subscription = cx.subscribe(&query, |this, _, event: &TextInputEvent, cx| {
                    if matches!(event, TextInputEvent::Changed) {
                        this.find_from_selection(cx);
                        this.reveal_match(cx);
                    }
                });
                self.find = Some(FindBar {
                    mode,
                    query: query.clone(),
                    matches: Vec::new(),
                    current: None,
                    _subscription: subscription,
                });
                query
            }
        };
        window.focus(&query.focus_handle(cx), cx);
        self.find_from_selection(cx);
        cx.notify();
    }

    pub(super) fn close_find(
        &mut self,
        _: &CloseFind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.find = None;
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(super) fn find_next(&mut self, _: &FindNext, window: &mut Window, cx: &mut Context<Self>) {
        if self
            .find
            .as_ref()
            .is_some_and(|find| find.mode == FindMode::Line)
        {
            self.jump_to_typed_line(window, cx);
        } else {
            self.step_match(true, cx);
        }
    }

    pub(super) fn find_previous(
        &mut self,
        _: &FindPrevious,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.step_match(false, cx);
    }

    fn step_match(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(find) = &mut self.find else {
            return;
        };
        let count = find.matches.len();
        if count == 0 {
            return;
        }
        find.current = Some(match find.current {
            None => 0,
            Some(current) if forward => (current + 1) % count,
            Some(current) => (current + count - 1) % count,
        });
        self.reveal_match(cx);
    }

    fn reveal_match(&mut self, cx: &mut Context<Self>) {
        let current = self
            .find
            .as_ref()
            .and_then(|find| find.matches.get(find.current?))
            .map(|(line, range)| (*line, range.start));
        if current.is_some() {
            self.reveal = current;
            cx.notify();
        }
    }

    fn jump_to_typed_line(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(find) = &self.find else {
            return;
        };
        let typed = find.query.read(cx).plain_text();
        let Ok(line) = typed.trim().trim_start_matches(':').parse::<usize>() else {
            return;
        };
        self.find = None;
        self.go_to_line(line, cx);
        window.focus(&self.focus_handle, cx);
    }

    /// Finds the field's text, from the selection on, as Zed starts from the cursor.
    fn find_from_selection(&mut self, cx: &mut Context<Self>) {
        let from = self
            .selection
            .map_or(0, |selection: LineSelection| *selection.range().start());
        self.find_from((from, 0), cx);
    }

    /// Finds the field's text again in the file just read, staying at the current match where
    /// it can.
    pub(super) fn refresh_matches(&mut self, cx: &mut Context<Self>) {
        let current = self
            .find
            .as_ref()
            .and_then(|find| find.matches.get(find.current?))
            .map(|(line, range)| (*line, range.start));
        match current {
            Some(current) => self.find_from(current, cx),
            None => self.find_from_selection(cx),
        }
    }

    /// Finds the field's text, the first match at or after a line and byte the current one.
    fn find_from(&mut self, from: (usize, usize), cx: &mut Context<Self>) {
        let Some(find) = &self.find else {
            return;
        };
        if find.mode == FindMode::Line {
            return;
        }
        let query = find.query.read(cx).plain_text();
        let matches = match self.text() {
            Some(text) => find_matches(text, &query),
            None => Vec::new(),
        };
        let current = matches
            .iter()
            .position(|(line, range)| (*line, range.start) >= from)
            .or((!matches.is_empty()).then_some(0));
        if let Some(find) = &mut self.find {
            find.matches = matches;
            find.current = current;
        }
        cx.notify();
    }

    /// The matches in a part of a line, clipped to it and counted from its start, and which of
    /// them is current.
    pub(super) fn matches_in(&self, line: usize, part: &Range<usize>) -> Vec<(Range<usize>, bool)> {
        let Some(find) = &self.find else {
            return Vec::new();
        };
        let start = find
            .matches
            .partition_point(|(at, range)| (*at, range.end) <= (line, part.start));
        find.matches[start..]
            .iter()
            .enumerate()
            .take_while(|(_, (at, range))| *at == line && range.start < part.end)
            .map(|(offset, (_, range))| {
                let shown =
                    range.start.max(part.start) - part.start..range.end.min(part.end) - part.start;
                (shown, find.current == Some(start + offset))
            })
            .collect()
    }
}

/// Where `query` is in the lines, ignoring case, each line's matches in order.
pub(super) fn find_matches(text: &FileText, query: &str) -> Vec<(usize, Range<usize>)> {
    let query = match find_query(query, FindOptions::default()) {
        Ok(Some(query)) => query,
        Ok(None) => return Vec::new(),
        // Only one far too long can fail.
        Err(error) => {
            log::error!("couldn't search a file: {error}");
            return Vec::new();
        }
    };
    let mut matches = Vec::new();
    for (index, line) in text.lines().enumerate() {
        matches.extend(query.find_iter(line).map(|found| (index, found.range())));
    }
    matches
}
