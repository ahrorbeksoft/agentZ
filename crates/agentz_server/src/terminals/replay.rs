//! A terminal's screen as escape sequences, to hand it to the server taking over.

use alacritty_terminal::Grid;
use alacritty_terminal::event::EventListener;
use alacritty_terminal::grid::Dimensions;
use alacritty_terminal::index::{Column, Line};
use alacritty_terminal::term::cell::{Cell, Flags, Hyperlink};
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{Color as AlacColor, CursorShape, CursorStyle, Rgb};

/// The screen and scrollback as escape sequences that draw them again in a new terminal of the
/// same size (herdr hands its panes' screens over the same way): the normal screen with its
/// history, then the alternate screen if it's showing, then the modes and the cursor's shape
/// programs set.
pub(super) fn screen_replay<T: EventListener>(term: &mut Term<T>) -> String {
    let mut replay = String::new();
    if term.mode().contains(TermMode::ALT_SCREEN) {
        let alternate = term.grid().clone();
        // The normal screen is only reachable by swapping, and swapping back clears the
        // alternate one, which is put back from the copy.
        term.swap_alt();
        write_grid(&mut replay, term.grid(), true);
        term.swap_alt();
        *term.grid_mut() = alternate;
        replay.push_str("\x1b[?1049h");
        write_grid(&mut replay, term.grid(), false);
    } else {
        write_grid(&mut replay, term.grid(), true);
    }
    let mode = *term.mode();
    for (flag, set, on_by_default) in [
        (TermMode::SHOW_CURSOR, "\x1b[?25", true),
        (TermMode::APP_CURSOR, "\x1b[?1", false),
        (TermMode::LINE_WRAP, "\x1b[?7", true),
        (TermMode::MOUSE_REPORT_CLICK, "\x1b[?1000", false),
        (TermMode::MOUSE_DRAG, "\x1b[?1002", false),
        (TermMode::MOUSE_MOTION, "\x1b[?1003", false),
        (TermMode::FOCUS_IN_OUT, "\x1b[?1004", false),
        (TermMode::UTF8_MOUSE, "\x1b[?1005", false),
        (TermMode::SGR_MOUSE, "\x1b[?1006", false),
        (TermMode::ALTERNATE_SCROLL, "\x1b[?1007", true),
        (TermMode::BRACKETED_PASTE, "\x1b[?2004", false),
        (TermMode::INSERT, "\x1b[4", false),
        (TermMode::LINE_FEED_NEW_LINE, "\x1b[20", false),
    ] {
        let on = mode.contains(flag);
        if on != on_by_default {
            replay.push_str(set);
            replay.push(if on { 'h' } else { 'l' });
        }
    }
    if mode.contains(TermMode::APP_KEYPAD) {
        replay.push_str("\x1b=");
    }
    replay.push_str(&cursor_shape(term.cursor_style()));
    replay
}

/// The sequence (DECSCUSR) for a shape a program set: a shell or editor sends its own only as
/// its mode changes, so until then the cursor would be a block.
fn cursor_shape(style: CursorStyle) -> String {
    if style == CursorStyle::default() {
        return String::new();
    }
    let steady = match style.shape {
        CursorShape::Block => 2,
        CursorShape::Underline => 4,
        CursorShape::Beam => 6,
        // No program can ask for these.
        CursorShape::HollowBlock | CursorShape::Hidden => return String::new(),
    };
    format!("\x1b[{} q", steady - u8::from(style.blinking))
}

/// What the cells written so far leave set for the next.
#[derive(Default)]
struct Pen {
    /// The SGR sequence; empty for the default.
    style: String,
    link: Option<Hyperlink>,
}

impl Pen {
    /// Links the cells after to `link`, a hyperlink a program set (OSC 8). With its id, or a
    /// link that wraps would be one of its own on each line.
    fn set_link(&mut self, replay: &mut String, link: Option<Hyperlink>) {
        if self.link == link {
            return;
        }
        match &link {
            Some(link) => replay.push_str(&format!("\x1b]8;id={};{}\x1b\\", link.id(), link.uri())),
            None => replay.push_str("\x1b]8;;\x1b\\"),
        }
        self.link = link;
    }
}

/// Writes a grid's lines from the top-left of the screen, then puts the cursor and its pen
/// back. With history, writing past the bottom scrolls the earlier lines into the new
/// terminal's history.
fn write_grid(replay: &mut String, grid: &Grid<Cell>, with_history: bool) {
    let columns = grid.columns();
    let screen_lines = grid.screen_lines() as i32;
    let first = if with_history {
        -(grid.history_size() as i32)
    } else {
        0
    };
    // The alternate screen starts with the cursor the normal one left, its pen and link too.
    replay.push_str("\x1b[0m\x1b]8;;\x1b\\\x1b[H");
    let mut pen = Pen::default();
    for line in first..screen_lines {
        let row = &grid[Line(line)];
        let wraps = row[Column(columns - 1)].flags.contains(Flags::WRAPLINE);
        // A wrapped line is written whole, so the next one wraps onto a line of its own.
        let end = if wraps {
            columns
        } else {
            (0..columns)
                .rev()
                .find(|column| !is_default_blank(&row[Column(*column)]))
                .map_or(0, |column| column + 1)
        };
        for column in 0..end {
            let cell = &row[Column(column)];
            if cell
                .flags
                .intersects(Flags::WIDE_CHAR_SPACER | Flags::LEADING_WIDE_CHAR_SPACER)
            {
                continue;
            }
            write_cell(replay, &mut pen, cell);
        }
        if line < screen_lines - 1 && !wraps {
            // New lines take the pen's background.
            if !pen.style.is_empty() {
                replay.push_str("\x1b[0m");
                pen.style.clear();
            }
            replay.push_str("\r\n");
        }
    }
    replay.push_str("\x1b[0m");
    pen.style.clear();
    pen.set_link(replay, None);
    let cursor = &grid.cursor;
    let row = cursor.point.line.0 + 1;
    let column = cursor.point.column.0;
    if cursor.input_needs_wrap && column + 1 == columns {
        // Writing the last cell again leaves the cursor waiting to wrap, as it was.
        replay.push_str(&format!("\x1b[{row};{}H", column + 1));
        let cell = &grid[cursor.point];
        if !cell
            .flags
            .intersects(Flags::WIDE_CHAR_SPACER | Flags::WIDE_CHAR)
        {
            write_cell(replay, &mut pen, cell);
        }
    } else {
        replay.push_str(&format!("\x1b[{row};{}H", column + 1));
    }
    replay.push_str(&cell_style(&cursor.template));
    pen.set_link(replay, cursor.template.hyperlink());
}

fn write_cell(replay: &mut String, pen: &mut Pen, cell: &Cell) {
    pen.set_link(replay, cell.hyperlink());
    let style = cell_style(cell);
    if pen.style != style {
        replay.push_str(&style);
        pen.style = style;
    }
    replay.push(cell.c);
    if let Some(zerowidth) = cell.zerowidth() {
        replay.extend(zerowidth);
    }
}

/// A blank a new terminal shows by itself.
fn is_default_blank(cell: &Cell) -> bool {
    cell.c == ' '
        && cell.zerowidth().is_none()
        && cell.hyperlink().is_none()
        && cell.bg == AlacColor::Named(alacritty_terminal::vte::ansi::NamedColor::Background)
        && (cell.flags - Flags::WRAPLINE).is_empty()
}

/// The SGR sequence for the cell's colors and attributes, from a reset.
fn cell_style(cell: &Cell) -> String {
    let mut codes = vec!["0".to_string()];
    for (flag, code) in [
        (Flags::BOLD, "1"),
        (Flags::DIM, "2"),
        (Flags::ITALIC, "3"),
        (Flags::UNDERLINE, "4"),
        (Flags::DOUBLE_UNDERLINE, "4:2"),
        (Flags::UNDERCURL, "4:3"),
        (Flags::DOTTED_UNDERLINE, "4:4"),
        (Flags::DASHED_UNDERLINE, "4:5"),
        (Flags::INVERSE, "7"),
        (Flags::HIDDEN, "8"),
        (Flags::STRIKEOUT, "9"),
    ] {
        if cell.flags.contains(flag) {
            codes.push(code.to_string());
        }
    }
    codes.extend(color_code(cell.fg, 30, 90, 38));
    codes.extend(color_code(cell.bg, 40, 100, 48));
    if let Some(color) = cell.underline_color() {
        codes.extend(color_code(color, 0, 0, 58));
    }
    format!("\x1b[{}m", codes.join(";"))
}

/// `None` for the default colors.
fn color_code(
    color: AlacColor,
    base: usize,
    bright_base: usize,
    extended: usize,
) -> Option<String> {
    match color {
        AlacColor::Named(named) => match named as usize {
            index @ 0..=7 if base > 0 => Some((base + index).to_string()),
            index @ 8..=15 if bright_base > 0 => Some((bright_base + index - 8).to_string()),
            index @ 0..=15 => Some(format!("{extended};5;{index}")),
            _ => None,
        },
        AlacColor::Indexed(index) => Some(format!("{extended};5;{index}")),
        AlacColor::Spec(Rgb { r, g, b }) => Some(format!("{extended};2;{r};{g};{b}")),
    }
}
