//! The element that lays out, scrolls and paints the text, its chips, the selection and the
//! cursor, and the layout it leaves for the mouse and the input method.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    App, Bounds, ContentMask, CursorStyle, DispatchPhase, ElementId, ElementInputHandler, Entity,
    GlobalElementId, Hitbox, HitboxBehavior, Hsla, LayoutId, LongPressEvent, MouseMoveEvent,
    PaintQuad, Pixels, Point, SharedString, Style, TextAlign, TextRun, TouchPhase,
    TransformationMatrix, UnderlineStyle, Window, WrappedLine, fill, point, prelude::*, px, quad,
    relative, size,
};
use theme::ActiveTheme as _;

use crate::{CURSOR_WIDTH, Chip, ChipId, MASK, TextInput};

/// The text as last laid out.
pub(super) struct TextLayout {
    pub(super) bounds: Bounds<Pixels>,
    pub(super) line_height: Pixels,
    scroll_top: Pixels,
    scroll_left: Pixels,
    lines: Vec<LaidOutLine>,
    pub(super) rows: Vec<Row>,
    pub(super) chip_bounds: Vec<(ChipId, Bounds<Pixels>)>,
    /// The placeholder's rows, words and hint, while it has a hint: what a click takes.
    pub(super) offer_bounds: Vec<Bounds<Pixels>>,
    /// The placeholder's hint's box.
    pub(super) hint_bounds: Option<Bounds<Pixels>>,
    /// The lines last painted.
    pub(super) painted: Range<usize>,
}

/// One line of the shown text, wrapped into rows.
struct LaidOutLine {
    line: WrappedLine,
    /// Where it starts in the shown text.
    start: usize,
    /// Its top, with the first row's at zero.
    top: Pixels,
}

/// One row on screen.
#[derive(Clone, Copy)]
pub(super) struct Row {
    line: usize,
    /// Its range in the shown text.
    pub(super) start: usize,
    pub(super) end: usize,
    pub(super) top: Pixels,
}

impl TextLayout {
    fn row_x(&self, row: &Row, index: usize) -> Pixels {
        let line = &self.lines[row.line];
        let layout = &line.line.unwrapped_layout;
        layout.x_for_index(index - line.start) - layout.x_for_index(row.start - line.start)
    }

    /// The row an index of the shown text is on: at a wrap, the row it starts.
    pub(super) fn row_for_index(&self, index: usize) -> usize {
        self.rows
            .iter()
            .position(|row| index >= row.start && index < row.end)
            .or_else(|| self.rows.iter().rposition(|row| index == row.end))
            .unwrap_or(0)
    }

    /// The point of an index of the shown text, with the first row's top at zero.
    pub(super) fn position_for_index(&self, index: usize) -> Point<Pixels> {
        let Some(row) = self.rows.get(self.row_for_index(index)) else {
            return Point::default();
        };
        point(self.row_x(row, index), row.top)
    }

    /// The index of the shown text closest to a point, with the first row's top at zero.
    pub(super) fn index_for_position(&self, position: Point<Pixels>) -> usize {
        let Some(row) = self
            .rows
            .iter()
            .find(|row| position.y < row.top + self.line_height)
            .or(self.rows.last())
        else {
            return 0;
        };
        let line = &self.lines[row.line];
        let local = point(
            position.x.max(px(0.)),
            row.top - line.top + self.line_height / 2.,
        );
        let index = match line
            .line
            .closest_index_for_position(local, self.line_height)
        {
            Ok(index) | Err(index) => index,
        };
        (line.start + index).clamp(row.start, row.end)
    }

    pub(super) fn content_height(&self) -> Pixels {
        self.rows.len() as f32 * self.line_height
    }

    /// How far one line can scroll sideways: its width, with room for the cursor at its end,
    /// past the input's.
    pub(super) fn horizontal_overflow(&self) -> Pixels {
        let width = self
            .lines
            .iter()
            .map(|line| line.line.unwrapped_layout.width)
            .fold(px(0.), Pixels::max);
        (width + CURSOR_WIDTH - self.bounds.size.width).max(px(0.))
    }

    /// Where the text's origin is drawn, as it's scrolled.
    pub(super) fn text_origin(&self) -> Point<Pixels> {
        self.bounds.origin - point(self.scroll_left, self.scroll_top)
    }
}

pub(super) struct TextElement {
    pub(super) input: Entity<TextInput>,
}

/// What the shown text is made of for a layout.
#[derive(PartialEq)]
struct Shaping {
    text: SharedString,
    runs: Vec<TextRun>,
    font_size: Pixels,
    line_height: Pixels,
    is_placeholder: bool,
    /// Where the placeholder's hint is in the text, drawn in a box.
    hint_range: Option<Range<usize>>,
}

/// Between the placeholder's last word and its hint: an en space, which a row may end after.
const HINT_GAP: &str = "\u{2002}";
/// Inside the hint's box, either side of its text: narrow spaces no row ends at.
const HINT_PADDING: &str = "\u{202F}";

/// The text as measured for the layout, kept for prepaint to use rather than shape it again.
pub(super) struct Measured {
    shaping: Shaping,
    /// The last width it was shaped at, and its lines.
    lines: RefCell<Option<(Pixels, Vec<WrappedLine>)>>,
}

impl Measured {
    /// How many rows the text takes `width` wide, shaped again only if the width changed:
    /// the layout measures more than once.
    fn rows_at(&self, width: Pixels, window: &Window) -> usize {
        let mut lines = self.lines.borrow_mut();
        if lines.as_ref().is_none_or(|(shaped, _)| *shaped != width) {
            *lines = Some((width, shape(&self.shaping, Some(width), window)));
        }
        lines.as_ref().map_or(0, |(_, lines)| {
            lines
                .iter()
                .map(|line| line.wrap_boundaries().len() + 1)
                .sum::<usize>()
        })
    }

    /// The lines for a layout of `shaping` at `width`, if that's what was measured.
    fn take(&self, shaping: &Shaping, width: Option<Pixels>) -> Option<Vec<WrappedLine>> {
        if self.shaping != *shaping {
            return None;
        }
        let mut lines = self.lines.borrow_mut();
        match lines.take() {
            Some((shaped, lines)) if Some(shaped) == width => Some(lines),
            _ => None,
        }
    }
}

pub(super) struct PrepaintState {
    layout: TextLayout,
    cursor: Option<PaintQuad>,
    selection: Vec<PaintQuad>,
    chips: Vec<(PaintQuad, Option<(Bounds<Pixels>, SharedString)>)>,
    scrollbar: Option<PaintQuad>,
    is_placeholder: bool,
    /// The placeholder's rows while it's an offer, where the pointer is a hand.
    offer_hitboxes: Vec<Hitbox>,
    /// The element's own bounds, which the long-press listener hit-tests against.
    hitbox: Hitbox,
}

impl TextElement {
    fn shaping(input: &TextInput, window: &Window, cx: &App) -> Shaping {
        let style = window.text_style();
        let colors = cx.theme().colors();
        let content = if input.masked {
            SharedString::from(MASK.to_string().repeat(input.content.chars().count()))
        } else if input.keeps_line_breaks && input.content.contains('\n') {
            // One byte for another, so where things are in the text stays the same.
            SharedString::from(input.content.replace('\n', " "))
        } else {
            input.content.clone()
        };
        let is_placeholder = content.is_empty();
        let (text, color) = if is_placeholder {
            (input.placeholder.clone(), colors.text_placeholder)
        } else {
            (content, style.color)
        };
        let hint = input.placeholder_hint.as_ref().filter(|_| is_placeholder);
        let (text, hint_range) = match hint {
            Some(hint) => {
                let start = text.len() + HINT_GAP.len();
                let hinted = format!("{text}{HINT_GAP}{HINT_PADDING}{hint}{HINT_PADDING}");
                let end = hinted.len();
                (SharedString::from(hinted), Some(start..end))
            }
            None => (text, None),
        };
        let base = TextRun {
            len: text.len(),
            font: style.font(),
            color,
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let runs =
            if let Some(hint_range) = &hint_range {
                // Its text brightens under the pointer, as a button's.
                let hint_color = if input.hint_hovered {
                    colors.text
                } else {
                    color
                };
                vec![
                    TextRun {
                        len: hint_range.start,
                        ..base.clone()
                    },
                    TextRun {
                        len: hint_range.end - hint_range.start,
                        color: hint_color,
                        ..base
                    },
                ]
            } else if is_placeholder {
                vec![base]
            } else {
                let chip_font = gpui::Font {
                    family: theme::theme_settings(cx).buffer_font(cx).family.clone(),
                    ..style.font()
                };
                let marked = input.marked_range.as_ref().map(|range| {
                    input.display_offset(range.start)..input.display_offset(range.end)
                });
                let dimmed = input.dimmed_range.as_ref().map(|range| {
                    input.display_offset(range.start)..input.display_offset(range.end)
                });
                runs_for(
                    &text,
                    &base,
                    &chip_font,
                    &input.chips,
                    marked,
                    dimmed,
                    colors.text_placeholder,
                )
            };
        Shaping {
            text,
            runs,
            font_size: style.font_size.to_pixels(window.rem_size()),
            line_height: window.line_height(),
            is_placeholder,
            hint_range,
        }
    }
}

/// The runs for the shown text: chips in the code font, marked text underlined, and a range
/// such as dictation's volatile guess dimmed.
pub(super) fn runs_for(
    text: &str,
    base: &TextRun,
    chip_font: &gpui::Font,
    chips: &[Chip],
    marked: Option<Range<usize>>,
    dimmed: Option<Range<usize>>,
    dimmed_color: gpui::Hsla,
) -> Vec<TextRun> {
    let mut breaks = vec![0, text.len()];
    for chip in chips {
        breaks.extend([chip.range.start, chip.range.end]);
    }
    if let Some(marked) = &marked {
        breaks.extend([marked.start, marked.end]);
    }
    if let Some(dimmed) = &dimmed {
        breaks.extend([dimmed.start, dimmed.end]);
    }
    breaks.retain(|offset| *offset <= text.len());
    breaks.sort_unstable();
    breaks.dedup();
    breaks
        .windows(2)
        .map(|window| {
            let range = window[0]..window[1];
            let in_chip = chips
                .iter()
                .any(|chip| chip.range.start <= range.start && range.end <= chip.range.end);
            let is_marked = marked
                .as_ref()
                .is_some_and(|marked| marked.start <= range.start && range.end <= marked.end);
            let is_dimmed = dimmed
                .as_ref()
                .is_some_and(|dimmed| dimmed.start <= range.start && range.end <= dimmed.end);
            TextRun {
                len: range.end - range.start,
                font: if in_chip {
                    chip_font.clone()
                } else {
                    base.font.clone()
                },
                color: if is_dimmed { dimmed_color } else { base.color },
                underline: is_marked.then(|| UnderlineStyle {
                    color: Some(base.color),
                    thickness: px(1.0),
                    wavy: false,
                }),
                ..base.clone()
            }
        })
        .filter(|run| run.len > 0)
        .collect()
}

/// Shapes the shown text, `wrap_width` wide with several lines.
fn shape(shaping: &Shaping, wrap_width: Option<Pixels>, window: &Window) -> Vec<WrappedLine> {
    #[cfg(test)]
    SHAPED.with(|shaped| shaped.set(shaped.get() + 1));
    window
        .text_system()
        .shape_text(
            shaping.text.clone(),
            shaping.font_size,
            &shaping.runs,
            wrap_width,
            None,
        )
        .map(|lines| lines.into_vec())
        .unwrap_or_default()
}

#[cfg(test)]
thread_local! {
    /// How many times the text was shaped, for tests.
    pub(super) static SHAPED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// How many frames laid the input out, for tests.
    pub(super) static PREPAINTS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// Lays out the shown text from its shaped lines.
fn lay_out(
    shaped: Vec<WrappedLine>,
    shaping: &Shaping,
    bounds: Bounds<Pixels>,
    scroll_top: Pixels,
) -> TextLayout {
    let mut lines = Vec::new();
    let mut rows = Vec::new();
    let mut start = 0;
    let mut top = px(0.);
    for line in shaped {
        let wraps = line.wrap_boundaries().len();
        let mut row_start = start;
        for (index, boundary) in line.wrap_boundaries().iter().enumerate() {
            let glyph = &line.unwrapped_layout.runs[boundary.run_ix].glyphs[boundary.glyph_ix];
            let row_end = start + glyph.index;
            rows.push(Row {
                line: lines.len(),
                start: row_start,
                end: row_end,
                top: top + index as f32 * shaping.line_height,
            });
            row_start = row_end;
        }
        rows.push(Row {
            line: lines.len(),
            start: row_start,
            end: start + line.len(),
            top: top + wraps as f32 * shaping.line_height,
        });
        let len = line.len();
        lines.push(LaidOutLine { line, start, top });
        top += (wraps + 1) as f32 * shaping.line_height;
        // The `\n` after it.
        start += len + 1;
    }
    TextLayout {
        bounds,
        line_height: shaping.line_height,
        scroll_top,
        scroll_left: px(0.),
        lines,
        rows,
        chip_bounds: Vec::new(),
        offer_bounds: Vec::new(),
        hint_bounds: None,
        painted: 0..0,
    }
}

impl Element for TextElement {
    type RequestLayoutState = Option<Rc<Measured>>;
    type PrepaintState = PrepaintState;

    fn id(&self) -> Option<ElementId> {
        None
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let mut style = Style::default();
        style.size.width = relative(1.).into();
        let input = self.input.read(cx);
        let Some(max_lines) = input.max_lines else {
            style.size.height = window.line_height().into();
            return (window.request_layout(style, [], cx), None);
        };
        let min_lines = input.min_lines.min(max_lines);
        let measured = Rc::new(Measured {
            shaping: TextElement::shaping(input, window, cx),
            lines: RefCell::new(None),
        });
        // As tall as its rows, from `min_lines` up to `max_lines`, for the width it gets.
        let layout_id = window.request_measured_layout(style, {
            let measured = measured.clone();
            move |known, available, window, _| {
                let width = known.width.or(match available.width {
                    gpui::AvailableSpace::Definite(width) => Some(width),
                    _ => None,
                });
                let rows = width
                    .map(|width| measured.rows_at(width, window).max(1))
                    .unwrap_or(1);
                size(
                    width.unwrap_or_default(),
                    rows.clamp(min_lines, max_lines) as f32 * measured.shaping.line_height,
                )
            }
        });
        (layout_id, Some(measured))
    }

    fn prepaint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        measured: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        #[cfg(test)]
        PREPAINTS.with(|prepaints| prepaints.set(prepaints.get() + 1));
        let input = self.input.read(cx);
        let shaping = TextElement::shaping(input, window, cx);
        let wrap_width = input.max_lines.map(|_| bounds.size.width);
        let shaped = measured
            .as_ref()
            .and_then(|measured| measured.take(&shaping, wrap_width))
            .unwrap_or_else(|| shape(&shaping, wrap_width, window));
        let mut layout = lay_out(shaped, &shaping, bounds, input.scroll_top);
        let line_height = layout.line_height;

        // Keep the cursor in view, within what can scroll.
        let overflow = (layout.content_height() - bounds.size.height).max(px(0.));
        let mut scroll_top = input.scroll_top.min(overflow);
        if input.autoscroll && !shaping.is_placeholder {
            let cursor_top = layout
                .position_for_index(input.display_offset(input.cursor_offset()))
                .y;
            if cursor_top < scroll_top {
                scroll_top = cursor_top;
            } else if cursor_top + line_height > scroll_top + bounds.size.height {
                scroll_top = cursor_top + line_height - bounds.size.height;
            }
            scroll_top = scroll_top.clamp(px(0.), overflow);
        }
        layout.scroll_top = scroll_top;
        // One line scrolls sideways instead, keeping the cursor in view as it moves.
        if wrap_width.is_none() && !shaping.is_placeholder {
            let overflow = layout.horizontal_overflow();
            let mut scroll_left = input.scroll_left.min(overflow);
            if input.autoscroll {
                let cursor_x = layout
                    .position_for_index(input.display_offset(input.cursor_offset()))
                    .x;
                if cursor_x < scroll_left {
                    scroll_left = cursor_x;
                } else if cursor_x + CURSOR_WIDTH > scroll_left + bounds.size.width {
                    scroll_left = cursor_x + CURSOR_WIDTH - bounds.size.width;
                }
                scroll_left = scroll_left.clamp(px(0.), overflow);
            }
            layout.scroll_left = scroll_left;
        }
        let origin = layout.text_origin();
        let colors = cx.theme().colors();
        let local_player = cx.theme().players().local();

        let row_rect = |row: &Row, start_x: Pixels, end_x: Pixels| {
            Bounds::from_corners(
                origin + point(start_x, row.top),
                origin + point(end_x, row.top + line_height),
            )
        };
        let mut selection = Vec::new();
        let mut cursor = None;
        if shaping.is_placeholder {
            cursor = Some(fill(
                Bounds::new(bounds.origin, size(CURSOR_WIDTH, line_height)),
                local_player.cursor,
            ));
        } else {
            let start = input.display_offset(input.selected_range.start);
            let end = input.display_offset(input.selected_range.end);
            if start == end {
                let position = layout.position_for_index(start);
                cursor = Some(fill(
                    Bounds::new(origin + position, size(CURSOR_WIDTH, line_height)),
                    local_player.cursor,
                ));
            } else {
                for row in &layout.rows {
                    if row.end < start
                        || row.start > end
                        || (row.end == start && row.end != row.start)
                    {
                        continue;
                    }
                    let start_x = layout.row_x(row, start.max(row.start));
                    let mut end_x = layout.row_x(row, end.min(row.end));
                    // A selected line break shows as a little room at the row's end.
                    if end > row.end {
                        end_x += px(4.);
                    }
                    selection.push(fill(row_rect(row, start_x, end_x), local_player.selection));
                }
            }
        }

        let mut chips = Vec::new();
        if !shaping.is_placeholder {
            for chip in &input.chips {
                let row_index = layout.row_for_index(chip.range.start);
                let Some(row) = layout.rows.get(row_index).copied() else {
                    continue;
                };
                let start_x = layout.row_x(&row, chip.range.start);
                let end_x = if chip.range.end <= row.end {
                    layout.row_x(&row, chip.range.end)
                } else {
                    layout.row_x(&row, row.end)
                };
                let rect = row_rect(&row, start_x, end_x);
                let rect = Bounds::from_corners(
                    rect.origin + point(px(0.), px(1.)),
                    rect.bottom_right() - point(px(2.), px(1.)),
                );
                layout.chip_bounds.push((chip.id, rect));
                let icon_size = px(12.);
                let icon = Bounds::new(
                    point(
                        rect.left() + px(5.),
                        rect.top() + (rect.size.height - icon_size) / 2.,
                    ),
                    size(icon_size, icon_size),
                );
                chips.push((
                    quad(
                        rect,
                        px(4.),
                        gpui::transparent_black(),
                        px(1.),
                        colors.border,
                        Default::default(),
                    ),
                    Some((icon, chip.icon.clone())),
                ));
            }
        }

        if let Some(hint_range) = &shaping.hint_range {
            for row in &layout.rows {
                let end_x = layout.row_x(row, row.end);
                layout.offer_bounds.push(row_rect(row, px(0.), end_x));
            }
            let row_index = layout.row_for_index(hint_range.start);
            if let Some(row) = layout.rows.get(row_index).copied() {
                let start_x = layout.row_x(&row, hint_range.start);
                let end_x = layout.row_x(&row, hint_range.end.min(row.end));
                let rect = row_rect(&row, start_x, end_x);
                let rect = Bounds::from_corners(
                    rect.origin + point(px(0.), px(1.)),
                    rect.bottom_right() - point(px(0.), px(1.)),
                );
                layout.hint_bounds = Some(rect);
                chips.push((
                    quad(
                        rect,
                        px(4.),
                        gpui::transparent_black(),
                        px(1.),
                        colors.border,
                        Default::default(),
                    ),
                    None,
                ));
            }
        }

        // A line's height rounded to a phone's fractional pixels can be a hair over the box's.
        let scrollbar = (overflow >= px(1.)).then(|| {
            let visible = bounds.size.height / layout.content_height();
            let height = (bounds.size.height * visible).max(px(12.));
            let top = (bounds.size.height - height) * (scroll_top / overflow);
            quad(
                Bounds::new(
                    point(bounds.right() + px(4.), bounds.top() + top),
                    size(px(3.), height),
                ),
                px(1.5),
                colors.scrollbar_thumb_background,
                px(0.),
                gpui::transparent_black(),
                Default::default(),
            )
        });

        let offer_hitboxes = layout
            .offer_bounds
            .iter()
            .map(|bounds| window.insert_hitbox(*bounds, HitboxBehavior::Normal))
            .collect();
        let hitbox = window.insert_hitbox(bounds, HitboxBehavior::Normal);

        PrepaintState {
            layout,
            cursor,
            selection,
            chips,
            scrollbar,
            is_placeholder: shaping.is_placeholder,
            offer_hitboxes,
            hitbox,
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let focus_handle = self.input.read(cx).focus_handle.clone();
        window.handle_input(
            &focus_handle,
            ElementInputHandler::new(bounds, self.input.clone()),
            cx,
        );

        // On the window rather than the input, whose own listener hears only of moves over it:
        // a drag goes on past its edges, as in Zed's editor.
        window.on_mouse_event({
            let input = self.input.downgrade();
            move |event: &MouseMoveEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble {
                    input
                        .update(cx, |input, cx| input.drag_selection(event, cx))
                        .ok();
                }
            }
        });

        // A long press selects the word under the finger, drags out by words, and opens
        // the edit menu where it ends — the touch counterpart of the right-click menu.
        window.on_mouse_event({
            let input = self.input.downgrade();
            let entity = self.input.clone();
            let hitbox = prepaint.hitbox.clone();
            move |event: &LongPressEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                match event.phase {
                    TouchPhase::Started => {
                        if !hitbox.is_hovered(window) || window.default_prevented() {
                            return;
                        }
                        let claimed = input
                            .update(cx, |input, cx| {
                                input.long_press_started(event.start_position, window, cx);
                            })
                            .is_ok();
                        if claimed {
                            window.capture_long_press(&entity);
                            window.prevent_default();
                            cx.stop_propagation();
                        }
                    }
                    TouchPhase::Moved => {
                        if !window.has_long_press_capture(&entity) {
                            return;
                        }
                        input
                            .update(cx, |input, cx| {
                                let offset = input.index_for_mouse_position(event.position);
                                input.extend_selection(offset, cx);
                                cx.notify();
                            })
                            .ok();
                        cx.stop_propagation();
                    }
                    TouchPhase::Ended => {
                        if !window.has_long_press_capture(&entity) {
                            return;
                        }
                        // Still inside the touch's user gesture, which a keyboard request needs.
                        window.request_virtual_keyboard();
                        input
                            .update(cx, |input, cx| {
                                input.open_edit_menu(event.position, true, window, cx);
                            })
                            .ok();
                        cx.stop_propagation();
                    }
                    TouchPhase::Cancelled => {}
                }
            }
        });
        let layout = &mut prepaint.layout;
        let origin = layout.text_origin();
        let icon_color: Hsla = cx.theme().colors().icon_muted;
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            for selection in prepaint.selection.drain(..) {
                window.paint_quad(selection);
            }
            for (chip, _) in &prepaint.chips {
                window.paint_quad(chip.clone());
            }
            // Only the lines in view, as a few of a long text are, and with a line to spare
            // either side for glyphs that reach past theirs.
            let visible = window.content_mask().bounds;
            let line_height = layout.line_height;
            let line_bottom = |line: &LaidOutLine| {
                origin.y + line.top + line_height * (line.line.wrap_boundaries().len() + 1) as f32
            };
            let first = layout
                .lines
                .partition_point(|line| line_bottom(line) < visible.top() - line_height);
            let end = first
                + layout.lines[first..]
                    .iter()
                    .take_while(|line| origin.y + line.top <= visible.bottom() + line_height)
                    .count();
            layout.painted = first..end;
            for line in &layout.lines[first..end] {
                if let Err(error) = line.line.paint(
                    origin + point(px(0.), line.top),
                    layout.line_height,
                    TextAlign::Left,
                    None,
                    window,
                    cx,
                ) {
                    log::error!("failed to paint text input: {error:#}");
                }
            }
            for (_, icon) in &prepaint.chips {
                if let Some((bounds, path)) = icon
                    && let Err(error) = window.paint_svg(
                        *bounds,
                        path.clone(),
                        None,
                        TransformationMatrix::unit(),
                        icon_color,
                        cx,
                    )
                {
                    log::error!("failed to paint a chip's icon: {error:#}");
                }
            }
            if focus_handle.is_focused(window)
                && window.is_window_active()
                && self.input.read(cx).cursor_visible
                && let Some(cursor) = prepaint.cursor.take()
            {
                window.paint_quad(cursor);
            }
        });
        if let Some(scrollbar) = prepaint.scrollbar.take() {
            window.paint_quad(scrollbar);
        }
        for hitbox in &prepaint.offer_hitboxes {
            window.set_cursor_style(CursorStyle::PointingHand, hitbox);
        }

        let is_placeholder = prepaint.is_placeholder;
        let empty = TextLayout {
            bounds,
            line_height: prepaint.layout.line_height,
            scroll_top: prepaint.layout.scroll_top,
            scroll_left: prepaint.layout.scroll_left,
            lines: Vec::new(),
            rows: Vec::new(),
            chip_bounds: Vec::new(),
            offer_bounds: Vec::new(),
            hint_bounds: None,
            painted: 0..0,
        };
        let layout = std::mem::replace(&mut prepaint.layout, empty);
        self.input.update(cx, |input, _cx| {
            input.scroll_top = layout.scroll_top;
            input.scroll_left = layout.scroll_left;
            if !is_placeholder {
                input.autoscroll = false;
            }
            input.layout = Some(layout);
        });
    }
}
