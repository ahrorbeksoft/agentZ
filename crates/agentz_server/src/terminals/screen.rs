//! Reading a terminal's screen: as frames for clients, and as text for agents and searches.

use std::collections::VecDeque;

use agentz_protocol::terminal::{
    TerminalColor, TerminalCursor, TerminalCursorShape, TerminalFrame, TerminalLine,
    TerminalMatches, TerminalModes, TerminalPoint, TerminalRange, TerminalRun, TerminalSelection,
    TerminalStyle,
};
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Direction as AlacDirection, Line, Point as AlacPoint};
use alacritty_terminal::term::TermMode;
use alacritty_terminal::term::cell::Flags;
use alacritty_terminal::term::search::{RegexIter, RegexSearch};
use alacritty_terminal::vte::ansi::{Color as AlacColor, CursorShape as AlacCursorShape};

use super::{Terminal, links};

impl Terminal {
    pub(crate) fn selection_text(&self) -> Option<String> {
        self.term.lock().selection_to_string()
    }

    /// Where `query` appears as plain text, history included, as Zed's terminal searches.
    pub(crate) fn find(&self, query: &str) -> TerminalMatches {
        if query.is_empty() {
            return TerminalMatches::default();
        }
        let mut regex = match RegexSearch::new(&regex::escape(query)) {
            Ok(regex) => regex,
            Err(error) => {
                log::warn!("couldn't search the terminal: {error}");
                return TerminalMatches::default();
            }
        };
        let term = self.term.lock();
        let start = AlacPoint::new(term.topmost_line(), Column(0));
        let end = AlacPoint::new(term.bottommost_line(), term.last_column());
        let mut matches = VecDeque::new();
        let mut total = 0;
        for found in RegexIter::new(start, end, AlacDirection::Right, &term, &mut regex) {
            total += 1;
            if matches.len() == TerminalMatches::LIMIT {
                matches.pop_front();
            }
            matches.push_back(TerminalRange {
                start: point_from_alacritty(*found.start()),
                end: point_from_alacritty(*found.end()),
            });
        }
        TerminalMatches {
            matches: matches.into(),
            total,
        }
    }

    /// All the text, history included, with wrapped lines joined and trailing blank lines
    /// dropped.
    pub(crate) fn text(&self) -> String {
        let term = self.term.lock();
        let start = AlacPoint::new(term.topmost_line(), Column(0));
        let end = AlacPoint::new(term.bottommost_line(), term.last_column());
        let text = term.bounds_to_string(start, end);
        text.lines()
            .map(str::trim_end)
            .collect::<Vec<_>>()
            .join("\n")
            .trim_end()
            .to_string()
    }

    /// The visible screen's text, as herdr's `pane read --source visible` gives it.
    pub(crate) fn screen_text(&self) -> String {
        self.frame().text()
    }

    /// The bottom of the screen as agent detection reads it (herdr's `detection_text`): the
    /// screen's height of rows ending at the last non-blank row or the cursor, whichever is
    /// lower, wherever the view is scrolled. Each row is trimmed; blank rows at the end are
    /// dropped.
    pub(crate) fn detection_text(&self) -> String {
        let term = self.term.lock();
        let grid = term.grid();
        let screen_lines = term.screen_lines() as i32;
        let last = screen_lines - 1;
        let row_text = |line: i32| -> String {
            let row = &grid[Line(line)];
            let mut text = String::new();
            for column in 0..term.columns() {
                let cell = &row[Column(column)];
                if cell
                    .flags
                    .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
                {
                    continue;
                }
                text.push(cell.c);
                if let Some(zerowidth) = cell.zerowidth() {
                    text.extend(zerowidth);
                }
            }
            text.trim_end().to_string()
        };
        let end = if term.mode().contains(TermMode::ALT_SCREEN) {
            last
        } else {
            let last_non_blank = (0..screen_lines)
                .rev()
                .find(|line| !row_text(*line).is_empty())
                .unwrap_or(last);
            last_non_blank.max(grid.cursor.point.line.0)
        };
        let start = (end + 1 - screen_lines).max(-(grid.history_size() as i32));
        let mut rows: Vec<String> = (start..=end).map(row_text).collect();
        while rows.last().is_some_and(String::is_empty) {
            rows.pop();
        }
        if rows.is_empty() {
            return String::new();
        }
        let mut text = rows.join("\n");
        text.push('\n');
        text
    }

    /// The last `lines` lines of [`Self::text`].
    pub(crate) fn recent_text(&self, lines: usize) -> String {
        let text = self.text();
        let all: Vec<&str> = text.lines().collect();
        all[all.len().saturating_sub(lines)..].join("\n")
    }

    /// The whole screen as it's shown now.
    pub(crate) fn frame(&self) -> TerminalFrame {
        let term = self.term.lock();
        let content = term.renderable_content();
        let display_offset = content.display_offset;
        let columns = term.columns();
        let screen_lines = term.screen_lines();
        let mut rows: Vec<TerminalLine> = vec![TerminalLine::default(); screen_lines];
        let mut current: Option<(usize, TerminalRun)> = None;

        for indexed in content.display_iter {
            let row = (indexed.point.line.0 + display_offset as i32) as usize;
            let column = indexed.point.column.0;
            let cell = indexed.cell;
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            let style = style_from_cell(cell);
            let is_blank = cell.c == ' '
                && cell.zerowidth().is_none()
                && cell.bg
                    == AlacColor::Named(alacritty_terminal::vte::ansi::NamedColor::Background)
                && !cell
                    .flags
                    .intersects(Flags::INVERSE | Flags::ALL_UNDERLINES | Flags::STRIKEOUT);
            let is_wide = cell.flags.contains(Flags::WIDE_CHAR);

            let continues = match &current {
                Some((current_row, run)) => {
                    *current_row == row
                        && !is_blank
                        && !is_wide
                        && run.style == style
                        && run.column as usize + run.text.chars().count() == column
                        && cell.zerowidth().is_none()
                }
                None => false,
            };
            if continues {
                if let Some((_, run)) = current.as_mut() {
                    run.text.push(cell.c);
                }
                continue;
            }
            if let Some((run_row, run)) = current.take()
                && let Some(line) = rows.get_mut(run_row)
            {
                line.runs.push(run);
            }
            if is_blank {
                continue;
            }
            let mut text = String::new();
            text.push(cell.c);
            let mut style = style;
            if let Some(zerowidth) = cell.zerowidth() {
                text.extend(zerowidth);
                style.flags |= TerminalStyle::COMBINING;
            }
            let run = TerminalRun {
                column: column as u16,
                text,
                style,
            };
            if is_wide || cell.zerowidth().is_some() {
                // A run of its own, so later cells don't need to count its width.
                if let Some(line) = rows.get_mut(row) {
                    line.runs.push(run);
                }
            } else {
                current = Some((row, run));
            }
        }
        if let Some((run_row, run)) = current.take()
            && let Some(line) = rows.get_mut(run_row)
        {
            line.runs.push(run);
        }
        for (line, links) in rows.iter_mut().zip(links::screen_links(&*term)) {
            line.links = links;
        }

        let cursor = (content.cursor.shape != AlacCursorShape::Hidden)
            .then(|| {
                let row = content.cursor.point.line.0 + display_offset as i32;
                (0..screen_lines as i32)
                    .contains(&row)
                    .then(|| TerminalCursor {
                        row: row as u16,
                        column: content.cursor.point.column.0 as u16,
                        shape: match content.cursor.shape {
                            AlacCursorShape::Underline => TerminalCursorShape::Underline,
                            AlacCursorShape::Beam => TerminalCursorShape::Bar,
                            AlacCursorShape::HollowBlock => TerminalCursorShape::HollowBlock,
                            AlacCursorShape::Block | AlacCursorShape::Hidden => {
                                TerminalCursorShape::Block
                            }
                        },
                    })
            })
            .flatten();

        TerminalFrame {
            full: true,
            columns: columns as u16,
            screen_lines: screen_lines as u16,
            lines: rows
                .into_iter()
                .enumerate()
                .map(|(row, line)| (row as u16, line))
                .collect(),
            cursor,
            modes: modes_from_alacritty(content.mode),
            display_offset: display_offset as u32,
            history_lines: term.history_size() as u32,
            selection: content.selection.map(|range| TerminalSelection {
                start: point_from_alacritty(range.start),
                end: point_from_alacritty(range.end),
                is_block: range.is_block,
            }),
            title: self.title.clone(),
            exited: self.exit.clone(),
        }
    }
}

/// What a subscriber needs to go from the frame it has to the current one: `None` when
/// nothing changed. Both frames are full.
pub(crate) fn frame_changes(
    sent: &TerminalFrame,
    current: &TerminalFrame,
) -> Option<TerminalFrame> {
    if sent.columns != current.columns || sent.screen_lines != current.screen_lines {
        return Some(current.clone());
    }
    let lines: Vec<(u16, TerminalLine)> = current
        .lines
        .iter()
        .filter(|(row, line)| sent.line(*row) != Some(line))
        .cloned()
        .collect();
    let unchanged = lines.is_empty()
        && sent.cursor == current.cursor
        && sent.modes == current.modes
        && sent.display_offset == current.display_offset
        && sent.history_lines == current.history_lines
        && sent.selection == current.selection
        && sent.title == current.title
        && sent.exited == current.exited;
    if unchanged {
        return None;
    }
    Some(TerminalFrame {
        full: false,
        lines,
        ..current.clone()
    })
}

fn style_from_cell(cell: &alacritty_terminal::term::cell::Cell) -> TerminalStyle {
    let mut flags = 0;
    let mut set = |condition: bool, flag: u16| {
        if condition {
            flags |= flag;
        }
    };
    set(cell.flags.intersects(Flags::BOLD), TerminalStyle::BOLD);
    set(cell.flags.intersects(Flags::ITALIC), TerminalStyle::ITALIC);
    set(
        cell.flags.intersects(Flags::ALL_UNDERLINES) && !cell.flags.contains(Flags::UNDERCURL),
        TerminalStyle::UNDERLINE,
    );
    set(
        cell.flags.contains(Flags::UNDERCURL),
        TerminalStyle::UNDERCURL,
    );
    set(
        cell.flags.intersects(Flags::STRIKEOUT),
        TerminalStyle::STRIKEOUT,
    );
    set(cell.flags.contains(Flags::INVERSE), TerminalStyle::INVERSE);
    set(cell.flags.intersects(Flags::DIM), TerminalStyle::DIM);
    set(cell.flags.contains(Flags::HIDDEN), TerminalStyle::HIDDEN);
    set(cell.flags.contains(Flags::WIDE_CHAR), TerminalStyle::WIDE);
    // Zed underlines the hyperlinks a program sets.
    set(cell.hyperlink().is_some(), TerminalStyle::UNDERLINE);
    TerminalStyle {
        foreground: color_from_alacritty(cell.fg),
        background: color_from_alacritty(cell.bg),
        flags,
    }
}

fn color_from_alacritty(color: AlacColor) -> TerminalColor {
    match color {
        AlacColor::Named(named) => TerminalColor::Named(named as u16),
        AlacColor::Indexed(index) => TerminalColor::Indexed(index),
        AlacColor::Spec(rgb) => TerminalColor::Rgb(rgb.r, rgb.g, rgb.b),
    }
}

fn point_from_alacritty(point: AlacPoint) -> TerminalPoint {
    TerminalPoint {
        line: point.line.0,
        column: point.column.0 as u16,
    }
}

pub(super) fn modes_from_alacritty(mode: TermMode) -> TerminalModes {
    let pairs = [
        (TermMode::APP_CURSOR, TerminalModes::APP_CURSOR),
        (TermMode::APP_KEYPAD, TerminalModes::APP_KEYPAD),
        (TermMode::SHOW_CURSOR, TerminalModes::SHOW_CURSOR),
        (TermMode::LINE_WRAP, TerminalModes::LINE_WRAP),
        (TermMode::ORIGIN, TerminalModes::ORIGIN),
        (TermMode::INSERT, TerminalModes::INSERT),
        (
            TermMode::LINE_FEED_NEW_LINE,
            TerminalModes::LINE_FEED_NEW_LINE,
        ),
        (TermMode::FOCUS_IN_OUT, TerminalModes::FOCUS_IN_OUT),
        (TermMode::ALTERNATE_SCROLL, TerminalModes::ALTERNATE_SCROLL),
        (TermMode::BRACKETED_PASTE, TerminalModes::BRACKETED_PASTE),
        (TermMode::SGR_MOUSE, TerminalModes::SGR_MOUSE),
        (TermMode::UTF8_MOUSE, TerminalModes::UTF8_MOUSE),
        (TermMode::ALT_SCREEN, TerminalModes::ALT_SCREEN),
        (
            TermMode::MOUSE_REPORT_CLICK,
            TerminalModes::MOUSE_REPORT_CLICK,
        ),
        (TermMode::MOUSE_DRAG, TerminalModes::MOUSE_DRAG),
        (TermMode::MOUSE_MOTION, TerminalModes::MOUSE_MOTION),
        (TermMode::VI, TerminalModes::VI),
    ];
    let mut modes = TerminalModes::NONE;
    for (alacritty, ours) in pairs {
        if mode.contains(alacritty) {
            modes.insert(ours);
        }
    }
    modes
}
