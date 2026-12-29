//! A text file as the viewer holds it: whole, with where each line is, and as rows wrapped to
//! the panel's width. A line's place and a row's are looked up, never searched for, so the
//! size of a file, or of one line in it, costs nothing to draw.

use std::ops::Range;
use std::sync::Arc;

use collections::HashMap;
use gpui::{FontId, Pixels, TextSystem, px};

/// Spaces a tab shows as (copying keeps the tab).
pub(super) const TAB: &str = "    ";

/// The file's text and its lines. A clone shares both.
#[derive(Clone, Debug)]
pub(crate) struct FileText {
    text: Arc<str>,
    lines: Arc<[Line]>,
}

/// Without its line break. Files are read up to 64 MB, so its place fits.
#[derive(Clone, Copy, Debug)]
struct Line {
    start: u32,
    end: u32,
    /// Only plain characters, each as wide as the next in a monospaced font.
    is_plain: bool,
}

impl PartialEq for FileText {
    fn eq(&self, other: &Self) -> bool {
        self.text == other.text
    }
}

impl FileText {
    pub(super) fn new(text: String) -> Self {
        let mut lines = Vec::new();
        let mut start = 0;
        for line in text.split_inclusive('\n') {
            let next = start + line.len();
            let line = line.strip_suffix('\n').unwrap_or(line);
            let line = line.strip_suffix('\r').unwrap_or(line);
            lines.push(Line {
                start: start as u32,
                end: (start + line.len()) as u32,
                is_plain: line.bytes().all(|byte| (b' '..=b'~').contains(&byte)),
            });
            start = next;
        }
        if lines.is_empty() {
            lines.push(Line {
                start: 0,
                end: 0,
                is_plain: true,
            });
        }
        Self {
            text: text.into(),
            lines: lines.into(),
        }
    }

    /// Whether they're one file's text as read once, without comparing it.
    pub(super) fn is_same(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.lines, &other.lines)
    }

    pub(super) fn text(&self) -> &Arc<str> {
        &self.text
    }

    pub(super) fn line_count(&self) -> usize {
        self.lines.len()
    }

    /// A line's place in the text.
    pub(super) fn line_range(&self, index: usize) -> Range<usize> {
        self.lines
            .get(index)
            .map_or(0..0, |line| line.start as usize..line.end as usize)
    }

    pub(super) fn line(&self, index: usize) -> &str {
        &self.text[self.line_range(index)]
    }

    pub(super) fn lines(&self) -> impl Iterator<Item = &str> {
        (0..self.line_count()).map(|index| self.line(index))
    }
}

/// How wide the code font's characters are.
pub(super) struct CharWidths {
    text_system: Arc<TextSystem>,
    font: FontId,
    size: Pixels,
    /// What nearly every character is as wide as.
    cell: Pixels,
    is_monospaced: bool,
    others: HashMap<char, Pixels>,
}

impl CharWidths {
    pub(super) fn new(text_system: Arc<TextSystem>, font: FontId, size: Pixels) -> Self {
        let cell = text_system.layout_width(font, size, 'm');
        let narrow = text_system.layout_width(font, size, 'i');
        Self {
            text_system,
            font,
            size,
            cell,
            is_monospaced: (cell - narrow).abs() < px(0.01),
            others: HashMap::default(),
        }
    }

    pub(super) fn cell(&self) -> Pixels {
        self.cell
    }

    fn of(&mut self, character: char) -> Pixels {
        match character {
            '\t' => self.of(' ') * TAB.len() as f32,
            ' '..='~' if self.is_monospaced => self.cell,
            _ => *self.others.entry(character).or_insert_with(|| {
                self.text_system
                    .layout_width(self.font, self.size, character)
            }),
        }
    }
}

/// A row as drawn: a line, or a part of one too long for the panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Row {
    pub(super) line: u32,
    /// Where it starts in its line.
    pub(super) start: u32,
}

/// A file's rows for one width.
#[derive(Debug)]
pub(super) struct Rows(Vec<Row>);

impl Rows {
    /// Wraps each line to `width`. The rows after a line's first are `indent` narrower.
    pub(super) fn new(
        text: &FileText,
        width: Pixels,
        indent: Pixels,
        widths: &mut CharWidths,
    ) -> Self {
        let columns = |width: Pixels| ((width / widths.cell()).floor().max(1.)) as usize;
        let (first, rest) = (columns(width), columns(width - indent));
        let mut rows = Vec::with_capacity(text.line_count());
        for index in 0..text.line_count() {
            let line = index as u32;
            rows.push(Row { line, start: 0 });
            let content = text.line(index);
            if text.lines[index].is_plain && widths.is_monospaced {
                let mut start = 0;
                let mut room = first;
                while content.len() - start > room {
                    start += break_at(content.as_bytes(), start, room);
                    if start == content.len() {
                        break;
                    }
                    room = rest;
                    rows.push(Row {
                        line,
                        start: start as u32,
                    });
                }
            } else {
                wrap_measured(content, line, width, width - indent, widths, &mut rows);
            }
        }
        Self(rows)
    }

    pub(super) fn len(&self) -> usize {
        self.0.len()
    }

    pub(super) fn get(&self, index: usize) -> Option<Row> {
        self.0.get(index).copied()
    }

    /// A row's place in its line, whose length is `line_length`.
    pub(super) fn range(&self, index: usize, line_length: usize) -> Range<usize> {
        let Some(row) = self.get(index) else {
            return 0..0;
        };
        let end = self
            .get(index + 1)
            .filter(|next| next.line == row.line)
            .map_or(line_length, |next| next.start as usize);
        row.start as usize..end
    }

    /// The row a place in a line is in.
    pub(super) fn index_of(&self, line: usize, at: usize) -> usize {
        self.0
            .partition_point(|row| (row.line as usize, row.start as usize) <= (line, at))
            .saturating_sub(1)
    }
}

/// How many of the bytes from `start`, more than fit, go on a row of `room` columns: up to the
/// last space, or else to the last sign between words, or else all that fit.
fn break_at(line: &[u8], start: usize, room: usize) -> usize {
    let row = &line[start..start + room];
    // A row ending in a space has it past the edge, where it can't be seen.
    if line.get(start + room) == Some(&b' ') {
        return room + 1;
    }
    let after = |found: Option<usize>| found.map(|at| at + 1).filter(|at| *at > room / 3);
    after(row.iter().rposition(|byte| *byte == b' '))
        .or_else(|| after(row.iter().rposition(|byte| is_break(*byte as char))))
        .unwrap_or(room)
}

/// A sign a long word may break after.
fn is_break(character: char) -> bool {
    matches!(
        character,
        ' ' | '\t' | ',' | ';' | ':' | '/' | '\\' | '|' | '&' | '-' | '=' | ')' | ']' | '}' | '>'
    )
}

fn wrap_measured(
    content: &str,
    line: u32,
    first: Pixels,
    rest: Pixels,
    widths: &mut CharWidths,
    rows: &mut Vec<Row>,
) {
    let mut room = first.max(widths.cell());
    let mut start = 0;
    let mut used = px(0.);
    // The last place the row can break, and how wide it was there.
    let mut last_break: Option<(usize, Pixels)> = None;
    for (at, character) in content.char_indices() {
        let width = widths.of(character);
        // A combining mark goes with the character it's on, and a space can hang.
        if used + width > room && at > start && width > px(0.) && character != ' ' {
            let (next, width_there) = last_break
                .filter(|(_, width)| *width > room / 3.)
                .unwrap_or((at, used));
            rows.push(Row {
                line,
                start: next as u32,
            });
            start = next;
            used -= width_there;
            room = rest.max(widths.cell());
            last_break = None;
        }
        used += width;
        // Han and kana have no spaces: a row may break after any of them.
        if is_break(character) || character > '\u{2e80}' {
            last_break = Some((at + character.len_utf8(), used));
        }
    }
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, font};

    use super::*;

    fn rows(text: &str, columns: f32, cx: &mut TestAppContext) -> Vec<String> {
        cx.update(|cx| {
            let text_system = cx.text_system().clone();
            let font = text_system.resolve_font(&font("Helvetica"));
            let mut widths = CharWidths::new(text_system, font, px(10.));
            let text = FileText::new(text.to_string());
            let cell = widths.cell();
            let rows = Rows::new(&text, cell * columns, cell * 2., &mut widths);
            (0..rows.len())
                .filter_map(|index| {
                    let row = rows.get(index)?;
                    let line = text.line(row.line as usize);
                    assert_eq!(rows.index_of(row.line as usize, row.start as usize), index);
                    Some(line[rows.range(index, line.len())].to_string())
                })
                .collect()
        })
    }

    #[test]
    fn a_file_splits_into_its_lines() {
        let lines = |text: &str| {
            FileText::new(text.to_string())
                .lines()
                .map(str::to_string)
                .collect::<Vec<_>>()
        };
        assert_eq!(lines("one\r\n\ttwo\n"), ["one", "\ttwo"]);
        assert_eq!(lines("one\n\ntwo"), ["one", "", "two"]);
        assert_eq!(lines(""), [""]);
    }

    #[gpui::test]
    fn long_lines_wrap_at_words_and_long_words_anywhere(cx: &mut TestAppContext) {
        assert_eq!(
            rows("short\nlet total = add(one, two)", 12., cx),
            ["short", "let total = ", "add(one, ", "two)"]
        );
        assert_eq!(
            rows("abcdefghijklmnop", 6., cx),
            ["abcdef", "ghij", "klmn", "op"]
        );
        // Characters that aren't plain are measured, and break the same way.
        assert_eq!(
            rows("let größe = add(one, two)", 12., cx),
            ["let größe = ", "add(one, ", "two)"]
        );
        // Never nothing on a row, however narrow.
        assert_eq!(rows("ab\né", 0., cx), ["a", "b", "é"]);
    }

    /// One line of a few megabytes, as a minified script is, wraps at once. The limit is far
    /// over what a busy machine takes, and far under looking at the whole line for each row,
    /// some hundred billion characters.
    #[gpui::test]
    fn a_huge_line_wraps(cx: &mut TestAppContext) {
        let line = "abc,def(ghi);".repeat(200_000);
        let started = std::time::Instant::now();
        let rows = rows(&line, 80., cx);
        assert_eq!(rows.concat(), line);
        assert!(started.elapsed() < std::time::Duration::from_secs(30));
    }
}
