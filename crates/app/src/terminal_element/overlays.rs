//! What's painted over the grid: the cursor, the selection and search matches, and the link
//! under the mouse.

use agentz_protocol::terminal::{TerminalFrame, TerminalLink, TerminalRange};
use gpui::{
    App, BorderStyle, Bounds, Hsla, Pixels, Point, ShapedLine, Window, fill, outline, point, px,
    size,
};
use util::ResultExt as _;

use super::grid_layout::run_cells;
use crate::terminal_mouse::TerminalBounds;

pub(super) struct CursorLayout {
    pub(super) bounds: Bounds<Pixels>,
    pub(super) shape: CursorKind,
    pub(super) color: Hsla,
    pub(super) text: Option<ShapedLine>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum CursorKind {
    Block,
    Underline,
    Bar,
    Hollow,
}

impl CursorLayout {
    pub(super) fn paint(&self, origin: Point<Pixels>, window: &mut Window, cx: &mut App) {
        let bounds = self.bounds + origin;
        match self.shape {
            CursorKind::Block => {
                window.paint_quad(fill(bounds, self.color));
                if let Some(text) = &self.text {
                    text.paint(
                        bounds.origin,
                        bounds.size.height,
                        gpui::TextAlign::Left,
                        None,
                        window,
                        cx,
                    )
                    .log_err();
                }
            }
            CursorKind::Bar => {
                window.paint_quad(fill(
                    Bounds::new(bounds.origin, size(px(2.), bounds.size.height)),
                    self.color,
                ));
            }
            CursorKind::Underline => {
                window.paint_quad(fill(
                    Bounds::new(
                        point(bounds.origin.x, bounds.bottom() - px(2.)),
                        size(bounds.size.width, px(2.)),
                    ),
                    self.color,
                ));
            }
            CursorKind::Hollow => {
                window.paint_quad(outline(bounds, self.color, BorderStyle::Solid));
            }
        }
    }
}

/// The character under the cursor, which a block cursor draws over.
pub(super) fn character_at(
    frame: &TerminalFrame,
    row: u16,
    column: u16,
) -> Option<(String, usize)> {
    let line = frame.line(row)?;
    line.runs.iter().find_map(|run| {
        let columns = run.columns() as u16;
        if column < run.column || column >= run.column.saturating_add(columns) {
            return None;
        }
        run_cells(run)
            .into_iter()
            .find(|cell| column >= cell.column && column < cell.column + cell.columns)
            .map(|cell| (cell.text.to_string(), cell.columns as usize))
    })
}

/// A link under the mouse, on each screen row it's on: one that wraps is on several.
#[derive(Clone, Debug, PartialEq)]
pub struct HoveredLink {
    pub url: String,
    /// The program set it (OSC 8), so a plain click opens it too.
    pub explicit: bool,
    /// The screen rows it's on, with its columns on each.
    pub parts: Vec<(u16, std::ops::Range<u16>)>,
}

impl HoveredLink {
    pub(super) fn covers(&self, row: u16, column: u16) -> bool {
        self.parts
            .iter()
            .any(|(part_row, columns)| *part_row == row && columns.contains(&column))
    }
}

/// The link at a screen cell, with the rest of it on the rows it wraps across.
pub fn link_at(frame: &TerminalFrame, row: u16, column: u16) -> Option<HoveredLink> {
    let link = frame
        .line(row)?
        .links
        .iter()
        .find(|link| (link.start..link.end).contains(&column))?;
    let part_on = |row: u16, matches: &dyn Fn(&TerminalLink) -> bool| {
        frame.line(row).and_then(|line| {
            line.links
                .iter()
                .find(|other| other.url == link.url && matches(other))
        })
    };
    let mut parts = vec![(row, link.start..link.end)];
    let (mut part, mut part_row) = (link, row);
    while part.start == 0 && part_row > 0 {
        let Some(above) = part_on(part_row - 1, &|other| other.end == frame.columns) else {
            break;
        };
        part_row -= 1;
        parts.insert(0, (part_row, above.start..above.end));
        part = above;
    }
    let (mut part, mut part_row) = (link, row);
    while part.end == frame.columns && part_row + 1 < frame.screen_lines {
        let Some(below) = part_on(part_row + 1, &|other| other.start == 0) else {
            break;
        };
        part_row += 1;
        parts.push((part_row, below.start..below.end));
        part = below;
    }
    Some(HoveredLink {
        url: link.url.clone(),
        explicit: link.explicit,
        parts,
    })
}

/// The selection as one rectangle per line, relative to the grid's origin.
pub(super) fn selection_rects(
    frame: &TerminalFrame,
    first_row: u16,
    rows: u16,
    dimensions: &TerminalBounds,
) -> Vec<Bounds<Pixels>> {
    let Some(selection) = frame.selection else {
        return Vec::new();
    };
    let range = TerminalRange {
        start: selection.start,
        end: selection.end,
    };
    let mut rects = Vec::new();
    range_rects(
        range,
        selection.is_block,
        frame,
        first_row,
        rows,
        dimensions,
        &mut rects,
    );
    rects
}

/// The search's matches on screen, as Zed's terminal highlights them.
pub(super) fn match_rects(
    matches: &[TerminalRange],
    frame: &TerminalFrame,
    first_row: u16,
    rows: u16,
    dimensions: &TerminalBounds,
) -> Vec<Bounds<Pixels>> {
    let mut rects = Vec::new();
    for range in matches {
        range_rects(
            *range, false, frame, first_row, rows, dimensions, &mut rects,
        );
    }
    rects
}

/// The cells of `range` shown on screen, one rectangle per line, relative to the grid's
/// origin.
fn range_rects(
    range: TerminalRange,
    is_block: bool,
    frame: &TerminalFrame,
    first_row: u16,
    rows: u16,
    dimensions: &TerminalBounds,
    rects: &mut Vec<Bounds<Pixels>>,
) {
    let offset = frame.display_offset as i32 - first_row as i32;
    let start_line = range.start.line.saturating_add(offset);
    let end_line = range.end.line.saturating_add(offset);
    let last_line = rows as i32 - 1;
    if end_line < 0 || start_line > last_line {
        return;
    }
    let columns = frame.columns as usize;
    rects.extend(
        (start_line.max(0)..=end_line.min(last_line)).filter_map(|line| {
            let (start, end) = if is_block {
                (range.start.column as usize, range.end.column as usize + 1)
            } else {
                let start = if line == start_line {
                    range.start.column as usize
                } else {
                    0
                };
                let end = if line == end_line {
                    range.end.column as usize + 1
                } else {
                    columns
                };
                (start, end)
            };
            (end > start).then(|| {
                Bounds::new(
                    point(
                        dimensions.cell_width * start as f32,
                        dimensions.line_height * line as f32,
                    ),
                    size(
                        dimensions.cell_width * (end - start) as f32,
                        dimensions.line_height,
                    ),
                )
            })
        }),
    );
}
