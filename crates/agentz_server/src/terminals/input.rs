//! A client's input to a terminal: typing, pasting, resizing, scrolling and selecting.

use agentz_protocol::terminal::{
    TerminalInput, TerminalPoint, TerminalScroll, TerminalSelectionKind,
};
use alacritty_terminal::event::EventListener;
use alacritty_terminal::event_loop::Msg;
use alacritty_terminal::grid::{Dimensions, Scroll as AlacScroll};
use alacritty_terminal::index::{Column, Line, Point as AlacPoint, Side};
use alacritty_terminal::selection::{Selection, SelectionType};
use alacritty_terminal::term::{Term, TermMode};
use alacritty_terminal::vte::ansi::{ClearMode, Handler as _};

use super::{Terminal, TerminalSize};

impl Terminal {
    /// Applies a client's input. Returns whether the screen may have changed.
    pub(crate) fn input(&mut self, input: TerminalInput) -> bool {
        match input {
            TerminalInput::Bytes(bytes) => {
                // Typing jumps back to the prompt and drops the selection (Zed's `input`).
                {
                    let mut term = self.term.lock();
                    term.scroll_display(AlacScroll::Bottom);
                    term.selection = None;
                }
                self.write(bytes);
                true
            }
            TerminalInput::Paste(text) => {
                let bracketed = self.term.lock().mode().contains(TermMode::BRACKETED_PASTE);
                let text = encode_paste(&text, bracketed);
                self.input(TerminalInput::Bytes(text.into_bytes()))
            }
            TerminalInput::Resize {
                columns,
                screen_lines,
                cell_width,
                cell_height,
            } => {
                let size = TerminalSize {
                    columns: columns.max(2),
                    screen_lines: screen_lines.max(1),
                    cell_width,
                    cell_height,
                };
                if size == self.size {
                    return false;
                }
                self.size = size;
                if self.exit.is_none() {
                    self.send(Msg::Resize(size.window_size()));
                }
                self.term.lock().resize(size);
                true
            }
            TerminalInput::Scroll(scroll) => {
                self.term.lock().scroll_display(match scroll {
                    TerminalScroll::Lines(lines) => AlacScroll::Delta(lines),
                    TerminalScroll::PageUp => AlacScroll::PageUp,
                    TerminalScroll::PageDown => AlacScroll::PageDown,
                    TerminalScroll::Top => AlacScroll::Top,
                    TerminalScroll::Bottom => AlacScroll::Bottom,
                });
                true
            }
            TerminalInput::Select(None) => {
                self.term.lock().selection = None;
                true
            }
            TerminalInput::Select(Some(update)) => {
                let point = AlacPoint::new(
                    Line(update.point.line),
                    Column(update.point.column as usize),
                );
                let side = if update.right_half {
                    Side::Right
                } else {
                    Side::Left
                };
                let mut term = self.term.lock();
                match update.start {
                    Some(kind) => {
                        let kind = match kind {
                            TerminalSelectionKind::Simple => SelectionType::Simple,
                            TerminalSelectionKind::Semantic => SelectionType::Semantic,
                            TerminalSelectionKind::Lines => SelectionType::Lines,
                            TerminalSelectionKind::Block => SelectionType::Block,
                        };
                        term.selection = Some(Selection::new(kind, point, side));
                    }
                    None => {
                        if let Some(selection) = term.selection.as_mut() {
                            selection.update(point, side);
                        }
                    }
                }
                true
            }
            TerminalInput::SelectAll => {
                let mut term = self.term.lock();
                let start = AlacPoint::new(term.topmost_line(), Column(0));
                let end = AlacPoint::new(term.bottommost_line(), term.last_column());
                let mut selection = Selection::new(SelectionType::Simple, start, Side::Left);
                selection.update(end, Side::Right);
                term.selection = Some(selection);
                true
            }
            TerminalInput::ShowMatch(range) => {
                let mut term = self.term.lock();
                // A match from before the output moved on may be past the history's end.
                let point = |point: TerminalPoint| {
                    AlacPoint::new(
                        Line(
                            point
                                .line
                                .clamp(term.topmost_line().0, term.bottommost_line().0),
                        ),
                        Column((point.column as usize).min(term.last_column().0)),
                    )
                };
                let start = point(range.start);
                let end = point(range.end);
                let mut selection = Selection::new(SelectionType::Simple, start, Side::Left);
                selection.update(end, Side::Right);
                term.selection = Some(selection);
                term.scroll_to_point(start);
                true
            }
            TerminalInput::Clear => {
                clear(&mut self.term.lock());
                true
            }
            TerminalInput::Focus(focused) => {
                if self.term.lock().mode().contains(TermMode::FOCUS_IN_OUT) {
                    self.write(if focused {
                        &b"\x1b[I"[..]
                    } else {
                        &b"\x1b[O"[..]
                    });
                }
                false
            }
            TerminalInput::Palette(palette) => {
                self.palette = Some(palette);
                false
            }
        }
    }
}

/// Zed's `InternalEvent::Clear`: drops the history and the screen, moving the cursor's line to
/// the top.
fn clear<T: EventListener>(term: &mut Term<T>) {
    term.clear_screen(ClearMode::Saved);
    let cursor = term.grid().cursor.point;
    term.grid_mut().reset_region(..cursor.line);
    let columns = term.grid().columns();
    let line = term.grid()[cursor.line][..Column(columns)].to_vec();
    for (column, cell) in line.into_iter().enumerate() {
        term.grid_mut()[Line(0)][Column(column)] = cell;
    }
    term.grid_mut().cursor.point = AlacPoint::new(Line(0), cursor.column);
    let new_cursor = term.grid().cursor.point;
    if (new_cursor.line.0 as usize) < term.screen_lines().saturating_sub(1) {
        term.grid_mut().reset_region((new_cursor.line + 1)..);
    }
}

fn encode_paste(text: &str, bracketed: bool) -> String {
    if bracketed {
        // Windows clipboards hold CRLF; normalize before bracketed paste so
        // shells and editors that treat both CR and LF as Enter don't double breaks.
        format!(
            "\x1b[200~{}\x1b[201~",
            text.replace("\r\n", "\n").replace('\x1b', "")
        )
    } else {
        text.replace("\r\n", "\r").replace('\n', "\r")
    }
}

#[cfg(test)]
mod tests {
    use super::encode_paste;

    #[test]
    fn paste_normalizes_crlf_in_both_modes() {
        assert_eq!(encode_paste("a\r\nb\r\n", true), "\x1b[200~a\nb\n\x1b[201~");
        assert_eq!(encode_paste("a\r\nb\r\n", false), "a\rb\r");
        assert_eq!(encode_paste("a\x1bb", true), "\x1b[200~ab\x1b[201~");
    }
}
