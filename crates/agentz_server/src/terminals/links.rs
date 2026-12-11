//! Links on a terminal's screen, found as Zed's terminal finds them
//! (`terminal/src/alacritty/hyperlinks.rs`): hyperlinks the program set (OSC 8), and URLs in
//! the text, with Zed's regex and its trimming of the punctuation that ends a sentence. Zed's
//! file paths aren't looked for, since there's no editor here to open them in.

use std::sync::LazyLock;

use agentz_protocol::terminal::{TerminalLine, TerminalLink, TerminalStyle};
use alacritty_terminal::Term;
use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Flags, Hyperlink};
use regex::Regex;
use util::ResultExt as _;

/// Zed's `URL_REGEX`.
static URL_REGEX: LazyLock<Option<Regex>> = LazyLock::new(|| {
    Regex::new(
        r#"(ipfs:|ipns:|magnet:|mailto:|gemini://|gopher://|https://|http://|news:|file://|git://|ssh:|ftp://|zed://)[^\u{0000}-\u{001F}\u{007F}-\u{009F}<>"\s{-}\^⟨⟩`']+"#,
    )
    .log_err()
});

/// How far past the screen's edges a wrapped line is followed, for a URL that crosses them.
const MAX_WRAPPED_LINES: i32 = 20;

/// What a screen row's links are found from besides its runs, noted as the frame's cells are
/// read under the terminal's lock.
#[derive(Default)]
pub(super) struct RowMarks {
    /// It continues on the next row.
    pub(super) wraps: bool,
    /// Its last column is left empty for a wide character that didn't fit, and is skipped.
    pub(super) leading_spacer: bool,
    /// The hyperlinks the program set, by column, blank cells' included.
    pub(super) hyperlinks: Vec<(u16, Hyperlink)>,
}

/// A row as links are looked for in it: its text, and where each cell's character is.
struct LinkRow {
    text: String,
    cells: Vec<TextCell>,
    wraps: bool,
}

/// What links are found from, read under the terminal's lock: the rows past the screen's
/// edges that wrap into it, whole, and the marks of the screen's rows, whose text the
/// frame's runs have. The regex runs on it after the lock is let go, so the PTY's reader
/// isn't kept waiting.
pub(super) struct LinkSource {
    top: Line,
    columns: usize,
    above: Vec<LinkRow>,
    pub(super) rows: Vec<RowMarks>,
    below: Vec<LinkRow>,
}

impl LinkSource {
    /// Reads the rows past the screen's edges; `rows` are the screen's, read with its cells.
    pub(super) fn read<T: EventListener>(term: &Term<T>, rows: Vec<RowMarks>) -> Self {
        let screen_lines = term.screen_lines();
        let columns = term.columns();
        let grid = term.grid();
        let top = Line(-(grid.display_offset() as i32));
        let mut source = LinkSource {
            top,
            columns,
            above: Vec::new(),
            rows,
            below: Vec::new(),
        };
        if screen_lines == 0 || columns == 0 {
            return source;
        }
        let bottom = Line(top.0 + screen_lines as i32 - 1);
        let wraps = |line: Line| {
            grid[line][Column(columns - 1)]
                .flags
                .contains(Flags::WRAPLINE)
        };
        let mut first = top;
        while first > term.topmost_line() && top.0 - first.0 < MAX_WRAPPED_LINES && wraps(first - 1)
        {
            first = first - 1;
        }
        source.above = (first.0..top.0)
            .map(|line| grid_row(term, Line(line)))
            .collect();
        let mut last = bottom;
        while last < term.bottommost_line() && last.0 - bottom.0 < MAX_WRAPPED_LINES && wraps(last)
        {
            last = last + 1;
            source.below.push(grid_row(term, last));
        }
        source
    }

    /// Each screen row's links, from the top of what's shown, with the screen's text from
    /// its runs.
    pub(super) fn links(self, screen: &[(u16, TerminalLine)]) -> Vec<Vec<TerminalLink>> {
        let mut links = vec![Vec::new(); self.rows.len()];
        if self.columns == 0 {
            return links;
        }
        let first = self.top.0 - self.above.len() as i32;
        let columns = self.columns;
        let screen_rows = self
            .rows
            .iter()
            .zip(screen)
            .map(|(marks, (_, line))| SourceRow::Screen(line, marks));
        let rows = self
            .above
            .into_iter()
            .map(SourceRow::Grid)
            .chain(screen_rows)
            .chain(self.below.into_iter().map(SourceRow::Grid));
        // Rows that wrap into one another are one text, as in the grid.
        let mut group = Vec::new();
        let mut group_line = first;
        for row in rows {
            let wraps = row.wraps();
            group.push(row);
            if !wraps {
                let lines = group.len() as i32;
                find_group_links(&mut group, group_line, columns, self.top, &mut links);
                group_line += lines;
            }
        }
        find_group_links(&mut group, group_line, columns, self.top, &mut links);
        for row in &mut links {
            row.sort_by_key(|link| link.start);
        }
        links
    }
}

/// The links in a group of rows that wrap into one another, the first of them at `line`;
/// leaves the group empty.
fn find_group_links(
    group: &mut Vec<SourceRow>,
    line: i32,
    columns: usize,
    top: Line,
    links: &mut [Vec<TerminalLink>],
) {
    // Every scheme the regex finds has a colon, so most rows have nothing to look for and
    // aren't put back into text.
    if !group.iter().any(SourceRow::may_have_links) {
        group.clear();
        return;
    }
    let mut joined: Option<LinkRow> = None;
    for (index, row) in group.drain(..).enumerate() {
        let mut row = row.into_link_row(columns);
        for cell in &mut row.cells {
            cell.line = line + index as i32;
        }
        match joined.as_mut() {
            None => joined = Some(row),
            Some(joined) => {
                let offset = joined.text.len();
                joined.text.push_str(&row.text);
                joined
                    .cells
                    .extend(row.cells.into_iter().map(|cell| TextCell {
                        offset: cell.offset + offset,
                        ..cell
                    }));
            }
        }
    }
    if let Some(joined) = joined {
        find_links(joined, top, links);
    }
}

/// A row links are looked for in: one read from the grid past the screen's edges, or one of
/// the screen's, whose text is in its runs.
enum SourceRow<'a> {
    Grid(LinkRow),
    Screen(&'a TerminalLine, &'a RowMarks),
}

impl SourceRow<'_> {
    fn wraps(&self) -> bool {
        match self {
            SourceRow::Grid(row) => row.wraps,
            SourceRow::Screen(_, marks) => marks.wraps,
        }
    }

    fn may_have_links(&self) -> bool {
        match self {
            SourceRow::Grid(row) => {
                row.text.contains(':') || row.cells.iter().any(|cell| cell.hyperlink.is_some())
            }
            SourceRow::Screen(line, marks) => {
                !marks.hyperlinks.is_empty() || line.runs.iter().any(|run| run.text.contains(':'))
            }
        }
    }

    fn into_link_row(self, columns: usize) -> LinkRow {
        match self {
            SourceRow::Grid(row) => row,
            SourceRow::Screen(line, marks) => screen_row(line, marks, columns),
        }
    }
}

/// A row read from the grid, for the rows past the screen's edges.
fn grid_row<T: EventListener>(term: &Term<T>, line: Line) -> LinkRow {
    let row = &term.grid()[line];
    let columns = term.columns();
    let mut text = String::new();
    let mut cells = Vec::new();
    for column in 0..columns {
        let cell = &row[Column(column)];
        if cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
        {
            continue;
        }
        cells.push(TextCell {
            offset: text.len(),
            line: 0,
            column: column as u16,
            columns: if cell.flags.contains(Flags::WIDE_CHAR) {
                2
            } else {
                1
            },
            hyperlink: cell.hyperlink(),
        });
        text.push(cell.c);
        if let Some(zerowidth) = cell.zerowidth() {
            text.extend(zerowidth);
        }
    }
    LinkRow {
        text,
        cells,
        wraps: columns > 0 && row[Column(columns - 1)].flags.contains(Flags::WRAPLINE),
    }
}

/// A screen row's text as the grid has it, from its runs: the cells between them are blank.
fn screen_row(line: &TerminalLine, marks: &RowMarks, columns: usize) -> LinkRow {
    let mut text = String::with_capacity(columns);
    let mut cells = Vec::with_capacity(columns);
    let mut hyperlinks = marks.hyperlinks.iter().peekable();
    let mut push = |text: &mut String, column: u16, columns: u16, characters: &str| {
        while hyperlinks.next_if(|(at, _)| *at < column).is_some() {}
        let hyperlink = hyperlinks
            .next_if(|(at, _)| *at == column)
            .map(|(_, hyperlink)| hyperlink.clone());
        cells.push(TextCell {
            offset: text.len(),
            line: 0,
            column,
            columns,
            hyperlink,
        });
        text.push_str(characters);
    };
    let skips = |column: usize| marks.leading_spacer && column + 1 == columns;
    let mut column = 0usize;
    for run in &line.runs {
        let start = run.column as usize;
        for blank in column..start {
            if !skips(blank) {
                push(&mut text, blank as u16, 1, " ");
            }
        }
        if run.style.has(TerminalStyle::WIDE) || run.style.has(TerminalStyle::COMBINING) {
            let width = run.columns();
            push(&mut text, run.column, width as u16, &run.text);
            column = start + width;
        } else {
            let mut buffer = [0; 4];
            for (index, character) in run.text.chars().enumerate() {
                push(
                    &mut text,
                    (start + index) as u16,
                    1,
                    character.encode_utf8(&mut buffer),
                );
            }
            column = start + run.text.chars().count();
        }
    }
    for blank in column..columns {
        if !skips(blank) {
            push(&mut text, blank as u16, 1, " ");
        }
    }
    LinkRow {
        text,
        cells,
        wraps: marks.wraps,
    }
}

/// A cell of a wrapped line: where its character starts in the line's text, and its place.
struct TextCell {
    offset: usize,
    /// Its grid line, set as rows are joined.
    line: i32,
    column: u16,
    columns: u16,
    hyperlink: Option<Hyperlink>,
}

/// The links in rows that wrap into one another.
fn find_links(row: LinkRow, top: Line, links: &mut [Vec<TerminalLink>]) {
    let LinkRow { text, cells, .. } = row;
    let mut start = 0;
    while start < cells.len() {
        let Some(hyperlink) = cells[start].hyperlink.clone() else {
            start += 1;
            continue;
        };
        let end = cells[start..]
            .iter()
            .position(|cell| cell.hyperlink.as_ref() != Some(&hyperlink))
            .map_or(cells.len(), |length| start + length);
        add_link(links, top, &cells[start..end], hyperlink.uri(), true);
        start = end;
    }

    let Some(regex) = URL_REGEX.as_ref() else {
        return;
    };
    for found in regex.find_iter(&text) {
        let url = trim_url_punctuation(found.as_str());
        let start = cells.partition_point(|cell| cell.offset < found.start());
        let end = cells.partition_point(|cell| cell.offset < found.start() + url.len());
        let url_cells = &cells[start..end];
        // A hyperlink the program set wins over the text under it, as in Zed.
        if url_cells.iter().any(|cell| cell.hyperlink.is_some()) {
            continue;
        }
        add_link(links, top, url_cells, url, false);
    }
}

/// The link over `cells`, on each screen row it's on.
fn add_link(
    links: &mut [Vec<TerminalLink>],
    top: Line,
    cells: &[TextCell],
    url: &str,
    explicit: bool,
) {
    for row_cells in cells.chunk_by(|cell, next| cell.line == next.line) {
        let (Some(first), Some(last)) = (row_cells.first(), row_cells.last()) else {
            continue;
        };
        let Some(row_links) = usize::try_from(first.line - top.0)
            .ok()
            .and_then(|row| links.get_mut(row))
        else {
            continue;
        };
        row_links.push(TerminalLink {
            start: first.column,
            end: last.column + last.columns,
            url: url.to_string(),
            explicit,
        });
    }
}

/// Zed's `sanitize_url_punctuation`: drops what usually ends the sentence a URL is in rather
/// than the URL, and closing parentheses the URL didn't open.
fn trim_url_punctuation(url: &str) -> &str {
    let opened = url.matches('(').count();
    let mut closed = url.matches(')').count();
    let mut url = url;
    while let Some(last) = url.chars().last() {
        let trims = match last {
            '.' | ',' | ':' | ';' | '(' => true,
            ')' if closed > opened => {
                closed -= 1;
                true
            }
            _ => false,
        };
        if !trims {
            break;
        }
        url = &url[..url.len() - 1];
    }
    url
}

#[cfg(test)]
mod tests {
    use alacritty_terminal::term::Config;
    use alacritty_terminal::vte::ansi::Processor;

    use super::*;
    use crate::terminals::TerminalSize;

    fn links_on(columns: u16, screen_lines: u16, output: &str) -> Vec<Vec<TerminalLink>> {
        let size = TerminalSize {
            columns,
            screen_lines,
            ..TerminalSize::default()
        };
        let mut term = Term::new(
            Config::default(),
            &size,
            alacritty_terminal::event::VoidListener,
        );
        let mut processor: Processor = Processor::new();
        processor.advance(&mut term, output.as_bytes());
        let (frame, source) = crate::terminals::screen::read_screen(&term);
        source.links(&frame.lines)
    }

    fn link(start: u16, end: u16, url: &str) -> TerminalLink {
        TerminalLink {
            start,
            end,
            url: url.to_string(),
            explicit: false,
        }
    }

    #[test]
    fn urls_are_found_without_the_punctuation_after_them() {
        let links = links_on(
            60,
            3,
            "  ➜  Local:   http://localhost:5173/\r\nsee (https://zed.dev/docs).\r\nnone here",
        );
        assert_eq!(links[0], vec![link(14, 36, "http://localhost:5173/")]);
        assert_eq!(links[1], vec![link(5, 25, "https://zed.dev/docs")]);
        assert!(links[2].is_empty());
        assert_eq!(
            trim_url_punctuation("https://en.wikipedia.org/wiki/Rust_(language))."),
            "https://en.wikipedia.org/wiki/Rust_(language)"
        );
    }

    #[test]
    fn a_wrapped_url_is_a_link_on_each_of_its_rows() {
        let links = links_on(10, 3, "go https://example.com/a now");
        assert_eq!(
            links,
            [
                vec![link(3, 10, "https://example.com/a")],
                vec![link(0, 10, "https://example.com/a")],
                vec![link(0, 4, "https://example.com/a")],
            ]
        );
    }

    #[test]
    fn hyperlinks_the_program_set_win_over_the_text() {
        let links = links_on(
            40,
            1,
            "\x1b]8;;https://example.com/real\x1b\\https://shown.dev\x1b]8;;\x1b\\ end",
        );
        assert_eq!(
            links[0],
            vec![TerminalLink {
                explicit: true,
                ..link(0, 17, "https://example.com/real")
            }]
        );
    }

    #[test]
    fn a_wide_character_that_wrapped_and_blanks_in_a_hyperlink_keep_their_links() {
        // The wide character doesn't fit in the last column, which is skipped.
        let links = links_on(10, 2, "a http://漢/x");
        let url = "http://漢/x";
        assert_eq!(links, [vec![link(2, 9, url)], vec![link(0, 4, url)]]);
        let links = links_on(20, 1, "\x1b]8;;https://a.dev\x1b\\a b\x1b]8;;\x1b\\");
        assert_eq!(
            links[0],
            vec![TerminalLink {
                explicit: true,
                ..link(0, 3, "https://a.dev")
            }]
        );
    }
}
