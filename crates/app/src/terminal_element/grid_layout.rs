//! The grid laid out for painting: cells batched into text runs, backgrounds merged into
//! rectangles, and block characters drawn as rectangles so they tile.

use agentz_protocol::terminal::{TerminalColor, TerminalFrame, TerminalRun, TerminalStyle};
use collections::HashMap;
use gpui::{
    App, Bounds, Font, Hitbox, Hsla, Pixels, Point, TextRun, UnderlineStyle, Window, fill, point,
    px, size,
};
use theme::Theme;
use util::ResultExt as _;

use super::colors::{cell_style, convert_color};
use super::overlays::{CursorLayout, HoveredLink};
use crate::terminal_mouse::TerminalBounds;

/// Block element glyphs are painted on a subcell grid: each terminal cell is
/// divided into 8 columns (for eighth blocks) and 24 lines (LCM of the 8-way
/// splits of eighth blocks and the 3-way splits of sextants).
const BLOCK_SUBCELL_COLUMNS: i32 = 8;
const BLOCK_SUBCELL_LINES: i32 = 24;

/// Where the grid is drawn, kept by the view for mouse events.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GridLayout {
    pub bounds: TerminalBounds,
    /// The screen row drawn first: inline terminals skip the rows above their output.
    pub first_row: u16,
}

impl GridLayout {
    /// The bounds the mouse functions expect, which start at screen row 0.
    pub fn mouse_bounds(&self) -> TerminalBounds {
        let offset = self.bounds.line_height * self.first_row as f32;
        let mut bounds = self.bounds;
        bounds.bounds.origin.y -= offset;
        bounds.bounds.size.height += offset;
        bounds
    }
}

/// The information generated during layout that is necessary for painting.
pub struct LayoutState {
    pub(super) hitbox: Hitbox,
    pub(super) batched_text_runs: Vec<BatchedTextRun>,
    pub(super) block_element_rects: Vec<BlockElementLayoutRect>,
    pub(super) rects: Vec<LayoutRect>,
    pub(super) match_rects: Vec<Bounds<Pixels>>,
    pub(super) match_color: Hsla,
    pub(super) selection_rects: Vec<Bounds<Pixels>>,
    pub(super) selection_color: Hsla,
    pub(super) cursor: Option<CursorLayout>,
    pub(super) ime_cursor_bounds: Option<Bounds<Pixels>>,
    pub(super) background_color: Hsla,
    pub(super) dimensions: TerminalBounds,
    pub(super) font: Font,
    pub(super) font_size: Pixels,
    pub(super) foreground: Hsla,
    /// A link is under the mouse with Cmd (Ctrl) held, so the pointer is a hand.
    pub(super) over_link: bool,
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct LayoutPoint {
    line: i32,
    column: i32,
}

impl LayoutPoint {
    pub(super) fn new(line: i32, column: i32) -> Self {
        Self { line, column }
    }
}

/// A batched text run that combines multiple adjacent cells with the same style
#[derive(Debug)]
pub struct BatchedTextRun {
    pub start_point: LayoutPoint,
    pub text: String,
    pub cell_count: usize,
    pub style: TextRun,
}

impl BatchedTextRun {
    fn new(start_point: LayoutPoint, text: &str, style: TextRun) -> Self {
        let mut batch = BatchedTextRun {
            start_point,
            text: String::with_capacity(100),
            cell_count: 0,
            style: TextRun { len: 0, ..style },
        };
        batch.append(text);
        batch
    }

    fn can_append(&self, other_style: &TextRun) -> bool {
        self.style.font == other_style.font
            && self.style.color == other_style.color
            && self.style.background_color == other_style.background_color
            && self.style.underline == other_style.underline
            && self.style.strikethrough == other_style.strikethrough
    }

    /// Appends one cell: a character, with any zero-width characters that combine with it.
    fn append(&mut self, text: &str) {
        self.text.push_str(text);
        self.cell_count += 1;
        self.style.len += text.len();
    }

    pub(super) fn paint(
        &self,
        origin: Point<Pixels>,
        dimensions: &TerminalBounds,
        font_size: Pixels,
        window: &mut Window,
        cx: &mut App,
    ) {
        let position = point(
            origin.x + self.start_point.column as f32 * dimensions.cell_width,
            origin.y + self.start_point.line as f32 * dimensions.line_height,
        );
        window
            .text_system()
            .shape_line(
                self.text.clone().into(),
                font_size,
                std::slice::from_ref(&self.style),
                Some(dimensions.cell_width),
            )
            .paint(
                position,
                dimensions.line_height,
                gpui::TextAlign::Left,
                None,
                window,
                cx,
            )
            .log_err();
    }
}

#[derive(Clone, Debug)]
pub struct BlockElementLayoutRect {
    point: LayoutPoint,
    num_of_columns: usize,
    num_of_lines: usize,
    color: Hsla,
}

impl BlockElementLayoutRect {
    pub(super) fn paint(
        &self,
        origin: Point<Pixels>,
        dimensions: &TerminalBounds,
        window: &mut Window,
    ) {
        let subcell_width = dimensions.cell_width / BLOCK_SUBCELL_COLUMNS as f32;
        let subcell_height = dimensions.line_height / BLOCK_SUBCELL_LINES as f32;
        let position = point(
            origin.x + self.point.column as f32 * subcell_width,
            origin.y + self.point.line as f32 * subcell_height,
        );
        let size = size(
            subcell_width * self.num_of_columns as f32,
            subcell_height * self.num_of_lines as f32,
        );
        window.paint_quad(fill(Bounds::new(position, size), self.color));
    }
}

#[derive(Clone, Debug, Default)]
pub struct LayoutRect {
    point: LayoutPoint,
    num_of_cells: usize,
    color: Hsla,
}

impl LayoutRect {
    pub(super) fn paint(
        &self,
        origin: Point<Pixels>,
        dimensions: &TerminalBounds,
        window: &mut Window,
    ) {
        let position = point(
            (origin.x + self.point.column as f32 * dimensions.cell_width).floor(),
            origin.y + self.point.line as f32 * dimensions.line_height,
        );
        let size = size(
            (dimensions.cell_width * self.num_of_cells as f32).ceil(),
            dimensions.line_height,
        );
        window.paint_quad(fill(Bounds::new(position, size), self.color));
    }
}

/// Represents a rectangular region with a specific color on a logical grid.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct BackgroundRegion {
    pub(super) start_line: i32,
    pub(super) start_col: i32,
    pub(super) end_line: i32,
    pub(super) end_col: i32,
    pub(super) color: Hsla,
}

impl BackgroundRegion {
    pub(super) fn new(line: i32, col: i32, color: Hsla) -> Self {
        Self::with_extents(line, col, line, col, color)
    }

    pub(super) fn with_extents(
        start_line: i32,
        start_col: i32,
        end_line: i32,
        end_col: i32,
        color: Hsla,
    ) -> Self {
        BackgroundRegion {
            start_line,
            start_col,
            end_line,
            end_col,
            color,
        }
    }
}

/// Merges the block characters' rectangles into as few as neighbors allow, in one pass: first
/// those next to each other on the same lines, then those runs with one of the same columns
/// right under them. Both matter: they're painted at unrounded positions, where unjoined
/// neighbors can show a seam. They come as the cells do, by line and then by column, the lines
/// of one cell after each other, so what ends just before or above one was the last there. A
/// picture made of block characters has thousands, which comparing each with every other took a
/// tenth of a second or more of every frame.
pub(super) fn merge_block_regions(regions: Vec<BackgroundRegion>) -> Vec<BackgroundRegion> {
    let mut runs: Vec<BackgroundRegion> = Vec::with_capacity(regions.len());
    let mut last_on_lines: HashMap<(Hsla, i32, i32), usize> = HashMap::default();
    for region in regions {
        let lines = (region.color, region.start_line, region.end_line);
        if let Some(run) = last_on_lines
            .get(&lines)
            .and_then(|index| runs.get_mut(*index))
            && run.end_col + 1 == region.start_col
        {
            run.end_col = region.end_col;
            continue;
        }
        last_on_lines.insert(lines, runs.len());
        runs.push(region);
    }

    let mut merged: Vec<BackgroundRegion> = Vec::with_capacity(runs.len());
    let mut last_in_columns: HashMap<(Hsla, i32, i32), usize> = HashMap::default();
    for run in runs {
        let columns = (run.color, run.start_col, run.end_col);
        if let Some(above) = last_in_columns
            .get(&columns)
            .and_then(|index| merged.get_mut(*index))
            && above.end_line + 1 == run.start_line
        {
            above.end_line = run.end_line;
            continue;
        }
        last_in_columns.insert(columns, merged.len());
        merged.push(run);
    }
    merged
}

/// Merges background spans into rectangles as Zed's `merge_background_regions` does, in one pass.
/// A row's spans are whole already, since each cell extends the span before it, so all that's
/// left to merge is spans of the same columns and color on consecutive rows; each rectangle
/// keeps the place of its top span, so they're painted in the same order.
pub(super) fn merge_background_rows(spans: Vec<BackgroundRegion>) -> Vec<BackgroundRegion> {
    let mut merged: Vec<BackgroundRegion> = Vec::with_capacity(spans.len());
    // The rectangles reaching the row above and this row, left to right.
    let mut above: Vec<usize> = Vec::new();
    let mut here: Vec<usize> = Vec::new();
    let mut next_above = 0;
    let mut line = None;
    for span in spans {
        if line != Some(span.start_line) {
            above.clear();
            if line.is_some_and(|line| line + 1 == span.start_line) {
                std::mem::swap(&mut above, &mut here);
            }
            here.clear();
            next_above = 0;
            line = Some(span.start_line);
        }
        while above
            .get(next_above)
            .is_some_and(|index| merged[*index].start_col < span.start_col)
        {
            next_above += 1;
        }
        match above.get(next_above).copied() {
            Some(index)
                if merged[index].start_col == span.start_col
                    && merged[index].end_col == span.end_col
                    && merged[index].color == span.color =>
            {
                merged[index].end_line = span.end_line;
                here.push(index);
                next_above += 1;
            }
            _ => {
                here.push(merged.len());
                merged.push(span);
            }
        }
    }
    merged
}

/// One grid cell of a run: a character with the zero-width characters that combine with it.
pub(super) struct LayoutCell<'a> {
    pub(super) column: u16,
    pub(super) text: &'a str,
    pub(super) columns: u16,
}

pub(super) fn run_cells(run: &TerminalRun) -> impl Iterator<Item = LayoutCell<'_>> {
    let whole = run.style.has(TerminalStyle::WIDE) || run.style.has(TerminalStyle::COMBINING);
    let one = whole.then(|| LayoutCell {
        column: run.column,
        text: &run.text,
        columns: run.columns() as u16,
    });
    let each = (!whole).then(|| {
        run.text
            .char_indices()
            .enumerate()
            .map(|(index, (offset, character))| LayoutCell {
                column: run.column.saturating_add(index as u16),
                text: &run.text[offset..offset + character.len_utf8()],
                columns: 1,
            })
    });
    one.into_iter().chain(each.into_iter().flatten())
}

pub struct GridStyle {
    pub font: Font,
    pub minimum_contrast: f32,
}

/// Lays out screen rows `rows` of the frame, drawn from line 0, with `link` in its color.
pub fn layout_grid(
    frame: &TerminalFrame,
    rows: std::ops::Range<u16>,
    grid_style: &GridStyle,
    theme: &Theme,
    link: Option<(&HoveredLink, Hsla)>,
) -> (
    Vec<LayoutRect>,
    Vec<BatchedTextRun>,
    Vec<BlockElementLayoutRect>,
) {
    let mut batched_runs = Vec::new();
    let mut block_element_regions = Vec::new();
    let mut background_regions: Vec<BackgroundRegion> = Vec::new();
    let mut current_batch: Option<BatchedTextRun> = None;
    let mut contrast_cache = HashMap::default();

    for (display_line, row) in rows.enumerate() {
        let display_line = display_line as i32;
        if let Some(batch) = current_batch.take() {
            batched_runs.push(batch);
        }
        let Some(line) = frame.line(row) else {
            continue;
        };
        for run in &line.runs {
            let style = run.style;
            let (fg, bg) = if style.has(TerminalStyle::INVERSE) {
                (style.background, style.foreground)
            } else {
                (style.foreground, style.background)
            };
            let background = (bg != TerminalColor::BACKGROUND).then(|| convert_color(bg, theme));
            // A run's cells share their style, but for the contrast decorative characters
            // skip: worked out once for each kind it has, not for every cell.
            let mut text_style = None;
            let mut decorative_style = None;
            for cell in run_cells(run) {
                if let Some(color) = background {
                    for column in cell.column..cell.column.saturating_add(cell.columns) {
                        let col = column as i32;
                        if let Some(last_region) = background_regions.last_mut()
                            && last_region.color == color
                            && last_region.start_line == display_line
                            && last_region.end_line == display_line
                            && last_region.end_col + 1 == col
                        {
                            last_region.end_col = col;
                        } else {
                            background_regions.push(BackgroundRegion::new(
                                display_line,
                                col,
                                color,
                            ));
                        }
                    }
                }

                if style.has(TerminalStyle::HIDDEN) || is_blank(cell.text, style) {
                    continue;
                }
                let first_char = cell.text.chars().next().unwrap_or(' ');
                let decorative = is_decorative_character(first_char);
                let slot = if decorative {
                    &mut decorative_style
                } else {
                    &mut text_style
                };
                let run_style: &TextRun = slot.get_or_insert_with(|| {
                    cell_style(
                        decorative,
                        style,
                        fg,
                        bg,
                        theme,
                        grid_style,
                        &mut contrast_cache,
                    )
                });
                // Zed's link style for the link under the mouse.
                let linked =
                    link.filter(|(link, _)| link.covers(row, cell.column))
                        .map(|(_, color)| TextRun {
                            color,
                            underline: Some(UnderlineStyle {
                                color: Some(color),
                                thickness: px(1.0),
                                wavy: false,
                            }),
                            ..run_style.clone()
                        });
                let cell_style = linked.as_ref().unwrap_or(run_style);
                let cell_point = LayoutPoint::new(display_line, cell.column as i32);
                if collect_block_element_regions(
                    cell_point,
                    first_char,
                    cell_style.color,
                    &mut block_element_regions,
                ) {
                    if let Some(batch) = current_batch.take() {
                        batched_runs.push(batch);
                    }
                    continue;
                }

                match current_batch.as_mut() {
                    Some(batch)
                        if batch.can_append(cell_style)
                            && batch.start_point.line == cell_point.line
                            && batch.start_point.column + batch.cell_count as i32
                                == cell_point.column =>
                    {
                        batch.append(cell.text);
                    }
                    _ => {
                        if let Some(batch) = current_batch.take() {
                            batched_runs.push(batch);
                        }
                        current_batch = Some(BatchedTextRun::new(
                            cell_point,
                            cell.text,
                            linked.unwrap_or_else(|| run_style.clone()),
                        ));
                    }
                }
            }
        }
    }
    if let Some(batch) = current_batch {
        batched_runs.push(batch);
    }

    let mut rects = Vec::new();
    for region in merge_background_rows(background_regions) {
        for line in region.start_line..=region.end_line {
            rects.push(LayoutRect {
                point: LayoutPoint::new(line, region.start_col),
                num_of_cells: (region.end_col - region.start_col + 1) as usize,
                color: region.color,
            });
        }
    }
    let block_element_rects = merge_block_regions(block_element_regions)
        .into_iter()
        .map(|region| BlockElementLayoutRect {
            point: LayoutPoint::new(region.start_line, region.start_col),
            num_of_columns: (region.end_col - region.start_col + 1) as usize,
            num_of_lines: (region.end_line - region.start_line + 1) as usize,
            color: region.color,
        })
        .collect();
    (rects, batched_runs, block_element_rects)
}

fn is_blank(text: &str, style: TerminalStyle) -> bool {
    text == " "
        && !style.has(TerminalStyle::UNDERLINE)
        && !style.has(TerminalStyle::UNDERCURL)
        && !style.has(TerminalStyle::STRIKEOUT)
}

/// Checks if a character is a decorative block/box-like character that should
/// preserve its exact colors without contrast adjustment.
///
/// This specifically targets characters used as visual connectors, separators,
/// and borders where color matching with adjacent backgrounds is critical.
/// Regular icons (git, folders, etc.) are excluded as they need to remain readable.
pub(super) fn is_decorative_character(ch: char) -> bool {
    matches!(
        ch as u32,
        // Unicode Box Drawing and Block Elements
        0x2500..=0x257F // Box Drawing (└ ┐ ─ │ etc.)
        | 0x2580..=0x259F // Block Elements (▀ ▄ █ ░ ▒ ▓ etc.)
        | 0x25A0..=0x25FF // Geometric Shapes (■ ▶ ● etc. - includes triangular/circular separators)
        | 0x1FB00..=0x1FB3B // Symbols for Legacy Computing sextants used by terminal QR renderers

        // Private Use Area - Powerline separator symbols only
        | 0xE0B0..=0xE0B7 // Powerline separators: triangles (E0B0-E0B3) and half circles (E0B4-E0B7)
        | 0xE0B8..=0xE0BF // Powerline separators: corner triangles
        | 0xE0C0..=0xE0CA // Powerline separators: flames (E0C0-E0C3), pixelated (E0C4-E0C7), and ice (E0C8 & E0CA)
        | 0xE0CC..=0xE0D1 // Powerline separators: honeycombs (E0CC-E0CD) and lego (E0CE-E0D1)
        | 0xE0D2..=0xE0D7 // Powerline separators: trapezoid (E0D2 & E0D4) and inverted triangles (E0D6-E0D7)
    )
}

/// Returns the filled subcells of a sextant character as a bitmap, where
/// bit `row * 2 + column` is set when that 2x3 subcell is filled.
///
/// U+1FB00..=U+1FB3B enumerate all 2x3 fill combinations except the four
/// that already exist as Block Elements (empty, `▌` = 0b010101,
/// `▐` = 0b101010, and `█` = 0b111111), hence the gap adjustments.
pub(super) fn sextant_char_to_filled_bits(ch: char) -> Option<u8> {
    let offset = (ch as u32).checked_sub(0x1FB00)?;
    if offset > 0x3B {
        return None;
    }
    Some((offset + 1 + u32::from(offset >= 20) + u32::from(offset >= 40)) as u8)
}

/// Returns the filled quadrants of a quadrant character as a bitmap, where
/// bit `row * 2 + column` is set when that 2x2 subcell is filled.
fn quadrant_char_to_filled_bits(ch: char) -> Option<u8> {
    Some(match ch {
        '▘' => 0b0001,
        '▝' => 0b0010,
        '▖' => 0b0100,
        '▗' => 0b1000,
        '▚' => 0b1001,
        '▞' => 0b0110,
        '▛' => 0b0111,
        '▜' => 0b1011,
        '▙' => 0b1101,
        '▟' => 0b1110,
        _ => return None,
    })
}

/// Returns `(column, line, num_of_columns, num_of_lines)` in subcell units
/// for block element characters that consist of a single rectangle.
fn block_char_to_rect(ch: char) -> Option<(i32, i32, i32, i32)> {
    let codepoint = ch as u32;
    Some(match codepoint {
        // ▀ upper half
        0x2580 => (0, 0, 8, 12),
        // ▁▂▃▄▅▆▇█ lower blocks of 1..=8 eighths
        0x2581..=0x2588 => {
            let eighths = (codepoint - 0x2580) as i32;
            (0, 24 - eighths * 3, 8, eighths * 3)
        }
        // ▉▊▋▌▍▎▏ left blocks of 7..=1 eighths
        0x2589..=0x258F => (0, 0, (0x2590 - codepoint) as i32, 24),
        // ▐ right half
        0x2590 => (4, 0, 4, 24),
        // ▔ upper eighth
        0x2594 => (0, 0, 8, 3),
        // ▕ right eighth
        0x2595 => (7, 0, 1, 24),
        _ => return None,
    })
}

/// Approximates the shade characters `░▒▓` with the foreground color at
/// reduced opacity instead of the stipple patterns fonts use, trading
/// pattern fidelity for seamless cell coverage.
fn shade_char_to_opacity(ch: char) -> Option<f32> {
    match ch {
        '░' => Some(0.25),
        '▒' => Some(0.5),
        '▓' => Some(0.75),
        _ => None,
    }
}

pub(super) fn collect_block_element_regions(
    point: LayoutPoint,
    ch: char,
    color: Hsla,
    regions: &mut Vec<BackgroundRegion>,
) -> bool {
    if let Some((column, line, num_of_columns, num_of_lines)) = block_char_to_rect(ch) {
        push_block_element_region(
            point,
            column,
            line,
            num_of_columns,
            num_of_lines,
            color,
            regions,
        );
        return true;
    }

    if let Some(filled) = quadrant_char_to_filled_bits(ch) {
        for row in 0..2 {
            for column in 0..2 {
                if filled & (1 << (row * 2 + column)) != 0 {
                    push_block_element_region(point, column * 4, row * 12, 4, 12, color, regions);
                }
            }
        }
        return true;
    }

    if let Some(filled) = sextant_char_to_filled_bits(ch) {
        for row in 0..3 {
            for column in 0..2 {
                if filled & (1 << (row * 2 + column)) != 0 {
                    push_block_element_region(point, column * 4, row * 8, 4, 8, color, regions);
                }
            }
        }
        return true;
    }

    if let Some(opacity) = shade_char_to_opacity(ch) {
        push_block_element_region(point, 0, 0, 8, 24, color.opacity(opacity), regions);
        return true;
    }

    false
}

fn push_block_element_region(
    point: LayoutPoint,
    column: i32,
    line: i32,
    num_of_columns: i32,
    num_of_lines: i32,
    color: Hsla,
    regions: &mut Vec<BackgroundRegion>,
) {
    let start_line = point.line * BLOCK_SUBCELL_LINES + line;
    let start_col = point.column * BLOCK_SUBCELL_COLUMNS + column;
    let end_line = start_line + num_of_lines - 1;
    let end_col = start_col + num_of_columns - 1;

    // Extend the previous region when possible (e.g. runs of `█` in a QR
    // code), which leaves less to merge.
    if let Some(last_region) = regions.last_mut()
        && last_region.color == color
        && last_region.start_line == start_line
        && last_region.end_line == end_line
        && last_region.end_col + 1 == start_col
    {
        last_region.end_col = end_col;
        return;
    }

    regions.push(BackgroundRegion::with_extents(
        start_line, start_col, end_line, end_col, color,
    ));
}
