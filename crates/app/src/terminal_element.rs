//! The element that paints a terminal, from Zed's `terminal_view::terminal_element`: the grid
//! batched into text runs, backgrounds merged into rectangles, block characters drawn as
//! rectangles so they tile, then the selection and the cursor. The cells come from the frames
//! the server sends rather than from alacritty, and the cursor and selection are plain quads
//! because there's no editor to borrow them from.

mod colors;
mod grid_layout;
mod overlays;

pub use colors::terminal_palette;
pub use grid_layout::GridLayout;
pub use overlays::{HoveredLink, link_at};

use agentz_protocol::terminal::{TerminalCursorShape, TerminalFrame, TerminalModes};
use gpui::{
    App, Bounds, ContentMask, DispatchPhase, Element, ElementId, Entity, FocusHandle, Font,
    FontFeatures, FontStyle, GlobalElementId, Hitbox, InputHandler, InteractiveElement,
    Interactivity, LayoutId, ModifiersChangedEvent, MouseButton, MouseMoveEvent, Pixels, Point,
    TextRun, UTF16Selection, UnderlineStyle, Window, fill, point, px, relative, size,
};
use theme::ActiveTheme as _;
use util::ResultExt as _;

use crate::app_settings::AppSettingsStore;
use crate::terminal_entity::{Terminal, TerminalSize};
use crate::terminal_mouse::TerminalBounds;
use crate::terminal_view::TerminalView;
use colors::MINIMUM_CONTRAST;
use grid_layout::{GridStyle, LayoutState, layout_grid};
use overlays::{CursorKind, CursorLayout, character_at, match_rects, selection_rects};

/// Zed's `terminal.line_height` "standard". Its default, "comfortable" (1.618), spaced lines
/// further apart than the user wanted.
const LINE_HEIGHT: f32 = 1.3;
/// t3code's default terminal font size, smaller than the code font's.
pub const DEFAULT_FONT_SIZE: f32 = 12.;
/// t3code's bounds for the terminal font size.
pub const MIN_FONT_SIZE: f32 = 8.;
pub const MAX_FONT_SIZE: f32 = 20.;

/// The terminals' font size: the user's, else the default.
pub fn font_size(cx: &App) -> Pixels {
    let size = AppSettingsStore::global(cx)
        .read(cx)
        .settings()
        .terminal_font_size
        .unwrap_or(DEFAULT_FONT_SIZE)
        .clamp(MIN_FONT_SIZE, MAX_FONT_SIZE);
    px(size)
}

/// How a terminal sits in its parent.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TerminalMode {
    /// Fills its parent, which sizes the terminal, and scrolls through its history.
    Scrollable,
    /// As tall as its output, up to `max_lines`, as a tool call shows a command. The terminal
    /// keeps its own height and the parent scrolls.
    Inline { max_lines: usize },
}

/// The terminal font and the grid cell it gives.
pub struct TerminalMetrics {
    pub font: Font,
    pub font_size: Pixels,
    pub line_height: Pixels,
    pub cell_width: Pixels,
}

impl TerminalMetrics {
    pub fn new(window: &mut Window, cx: &App) -> Self {
        let settings = theme::theme_settings(cx);
        let buffer_font = settings.buffer_font(cx);
        let font = Font {
            family: buffer_font.family.clone(),
            features: FontFeatures::disable_ligatures(),
            fallbacks: buffer_font.fallbacks.clone(),
            weight: buffer_font.weight,
            style: FontStyle::Normal,
        };
        let font_size = font_size(cx);
        let line_height = px((f32::from(font_size) * LINE_HEIGHT).round());
        let text_system = window.text_system();
        let font_id = text_system.resolve_font(&font);
        let cell_width = text_system
            .advance(font_id, font_size, 'm')
            .map(|advance| advance.width)
            .unwrap_or(font_size * 0.6);
        Self {
            font,
            font_size,
            line_height,
            cell_width,
        }
    }
}

/// Screen rows an inline terminal shows: through the last one with output, or the cursor.
pub fn inline_rows(frame: &TerminalFrame, max_lines: usize) -> std::ops::Range<u16> {
    let last_output = (0..frame.screen_lines)
        .rev()
        .find(|row| frame.line(*row).is_some_and(|line| !line.text().is_empty()));
    let cursor_row = frame
        .cursor
        .filter(|_| frame.exited.is_none())
        .map(|cursor| cursor.row);
    let end = last_output.max(cursor_row).map_or(1, |row| row + 1);
    let lines = (end as usize).min(max_lines.max(1)) as u16;
    end - lines..end
}

/// The GPUI element that paints the terminal.
pub struct TerminalElement {
    terminal: Entity<Terminal>,
    view: Entity<TerminalView>,
    focus: FocusHandle,
    focused: bool,
    mode: TerminalMode,
    interactivity: Interactivity,
}

impl InteractiveElement for TerminalElement {
    fn interactivity(&mut self) -> &mut Interactivity {
        &mut self.interactivity
    }
}

impl TerminalElement {
    pub fn new(
        terminal: Entity<Terminal>,
        view: Entity<TerminalView>,
        focus: FocusHandle,
        focused: bool,
        mode: TerminalMode,
    ) -> Self {
        TerminalElement {
            terminal,
            view,
            focus: focus.clone(),
            focused,
            mode,
            interactivity: Interactivity::default(),
        }
        .track_focus(&focus)
    }

    fn register_mouse_listeners(&mut self, hitbox: &Hitbox, window: &mut Window) {
        let focus = self.focus.clone();
        let view = self.view.clone();

        self.interactivity.on_mouse_down(MouseButton::Left, {
            let focus = focus.clone();
            let view = view.clone();
            move |event, window, cx| {
                window.focus(&focus, cx);
                view.update(cx, |view, cx| view.mouse_down(event, cx));
            }
        });

        window.on_mouse_event({
            let view = view.clone();
            let hitbox = hitbox.clone();
            let focus = focus.clone();
            move |event: &MouseMoveEvent, phase, window, cx| {
                if phase != DispatchPhase::Bubble {
                    return;
                }
                let hovered = hitbox.is_hovered(window);
                if event.pressed_button.is_some()
                    && !cx.has_active_drag()
                    && focus.is_focused(window)
                {
                    view.update(cx, |view, cx| {
                        if view.selection_started() || hovered {
                            view.mouse_drag(event, hitbox.bounds, cx);
                        }
                    });
                }
                if hovered {
                    view.update(cx, |view, cx| view.mouse_move(event, cx));
                } else if view.read(cx).hovered_link().is_some() {
                    view.update(cx, |view, cx| view.leave_link(cx));
                }
            }
        });

        for button in [MouseButton::Left, MouseButton::Middle, MouseButton::Right] {
            self.interactivity.on_mouse_up(button, {
                let view = view.clone();
                let focus = focus.clone();
                let terminal = self.terminal.clone();
                move |event, window, cx| {
                    if !focus.is_focused(window) {
                        return;
                    }
                    if button != MouseButton::Left
                        && !terminal
                            .read(cx)
                            .modes()
                            .intersects(TerminalModes::MOUSE_MODE)
                    {
                        return;
                    }
                    view.update(cx, |view, cx| view.mouse_up(event, cx));
                }
            });
        }
        for button in [MouseButton::Middle, MouseButton::Right] {
            self.interactivity.on_mouse_down(button, {
                let view = view.clone();
                let focus = focus.clone();
                let terminal = self.terminal.clone();
                move |event, window, cx| {
                    if button == MouseButton::Right
                        && !terminal
                            .read(cx)
                            .modes()
                            .intersects(TerminalModes::MOUSE_MODE)
                    {
                        return;
                    }
                    window.focus(&focus, cx);
                    view.update(cx, |view, cx| view.mouse_down(event, cx));
                }
            });
        }

        if self.mode == TerminalMode::Scrollable {
            self.interactivity.on_scroll({
                let view = view.downgrade();
                move |event, _, cx| {
                    view.update(cx, |view, cx| view.scroll_wheel(event, cx))
                        .ok();
                }
            });
        }
    }
}

impl Element for TerminalElement {
    type RequestLayoutState = ();
    type PrepaintState = LayoutState;

    fn id(&self) -> Option<ElementId> {
        self.interactivity.element_id.clone()
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let height: gpui::Length = match self.mode {
            TerminalMode::Inline { max_lines } => {
                let line_height = TerminalMetrics::new(window, cx).line_height;
                let rows = self
                    .terminal
                    .read(cx)
                    .frame()
                    .map_or(1, |frame| inline_rows(frame, max_lines).len());
                // Round up to a whole device pixel so snapping doesn't lose a row.
                let scale_factor = window.scale_factor().max(1.);
                let height = rows as f32 * f32::from(line_height);
                px((height * scale_factor).ceil() / scale_factor).into()
            }
            TerminalMode::Scrollable => relative(1.).into(),
        };
        let layout_id = self.interactivity.request_layout(
            global_id,
            inspector_id,
            window,
            cx,
            |mut style, window, cx| {
                style.size.width = relative(1.).into();
                style.size.height = height;
                window.request_layout(style, None, cx)
            },
        );
        (layout_id, ())
    }

    fn prepaint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        self.interactivity.prepaint(
            global_id,
            inspector_id,
            bounds,
            bounds.size,
            window,
            cx,
            |_, _, hitbox, window, cx| {
                let hitbox =
                    hitbox.unwrap_or_else(|| window.insert_hitbox(bounds, Default::default()));
                let metrics = TerminalMetrics::new(window, cx);
                let theme = cx.theme().clone();
                let line_height = metrics.line_height;
                let cell_width = metrics.cell_width;
                let gutter = cell_width;
                let frame = self.terminal.read(cx).frame().cloned();

                let mut grid_size = bounds.size;
                grid_size.width -= gutter;
                // https://github.com/zed-industries/zed/issues/2750
                // if the terminal is one column wide, rendering 🦀
                // causes alacritty to misbehave.
                if grid_size.width < cell_width * 2.0 {
                    grid_size.width = cell_width * 2.0;
                }
                let mut origin = bounds.origin;
                origin.x += gutter;

                let scale_factor = window.scale_factor();
                if self.mode == TerminalMode::Scrollable {
                    let should_anchor_to_bottom = frame.as_ref().is_some_and(|frame| {
                        frame.modes.contains(TerminalModes::ALT_SCREEN)
                            || (frame.display_offset == 0
                                && frame
                                    .line(frame.screen_lines.saturating_sub(1))
                                    .is_some_and(|line| !line.runs.is_empty()))
                    });
                    let line_height_device_px =
                        (f32::from(line_height) * scale_factor).round().max(1.0) as i32;
                    let available_height_device_px = (f32::from(grid_size.height) * scale_factor)
                        .floor()
                        .max(0.0) as i32;
                    let rows = (available_height_device_px / line_height_device_px).max(1);
                    let snapped_height_device_px = rows * line_height_device_px;
                    let padding_device_px =
                        (available_height_device_px - snapped_height_device_px).max(0);
                    grid_size.height = px(snapped_height_device_px as f32 / scale_factor.max(1.0));
                    if should_anchor_to_bottom {
                        origin.y += px(padding_device_px as f32 / scale_factor.max(1.0));
                    }
                }

                // Snap to device pixels to avoid subpixel jitter while resizing.
                let snap_px = |value: Pixels| {
                    Pixels::from((f32::from(value) * scale_factor).floor() / scale_factor)
                };
                origin.x = snap_px(origin.x);
                origin.y = snap_px(origin.y);
                let dimensions = TerminalBounds {
                    cell_width,
                    line_height,
                    bounds: Bounds {
                        origin,
                        size: grid_size,
                    },
                };

                let grid_style = GridStyle {
                    font: metrics.font.clone(),
                    minimum_contrast: MINIMUM_CONTRAST,
                };
                let background_color = theme.colors().terminal_background;
                let player_color = theme.players().local();
                let match_color = theme.colors().search_match_background;

                let Some(frame) = frame else {
                    self.view.update(cx, |view, _| {
                        view.set_grid_layout(GridLayout {
                            bounds: dimensions,
                            first_row: 0,
                        })
                    });
                    return LayoutState {
                        hitbox,
                        batched_text_runs: Vec::new(),
                        block_element_rects: Vec::new(),
                        rects: Vec::new(),
                        match_rects: Vec::new(),
                        match_color,
                        selection_rects: Vec::new(),
                        selection_color: player_color.selection,
                        cursor: None,
                        ime_cursor_bounds: None,
                        background_color,
                        dimensions,
                        font: metrics.font,
                        font_size: metrics.font_size,
                        foreground: theme.colors().terminal_foreground,
                        over_link: false,
                    };
                };

                let rows = match self.mode {
                    TerminalMode::Scrollable => {
                        0..frame.screen_lines.min(dimensions.num_lines() as u16)
                    }
                    TerminalMode::Inline { max_lines } => inline_rows(&frame, max_lines),
                };
                let first_row = rows.start;
                let row_count = rows.len() as u16;

                let terminal_size = TerminalSize {
                    columns: dimensions.num_columns().max(2) as u16,
                    screen_lines: match self.mode {
                        TerminalMode::Scrollable => dimensions.num_lines().max(1) as u16,
                        // An inline terminal keeps its height; only the width follows the
                        // view.
                        TerminalMode::Inline { .. } => frame.screen_lines,
                    },
                    cell_width: f32::from(cell_width).round() as u16,
                    cell_height: f32::from(line_height).round() as u16,
                };
                let view = self.view.entity_id();
                self.terminal
                    .update(cx, |terminal, cx| terminal.resize(view, terminal_size, cx));
                self.view.update(cx, |view, _| {
                    view.set_grid_layout(GridLayout {
                        bounds: dimensions,
                        first_row,
                    })
                });

                // As Zed shows a link, only while Cmd (Ctrl) is held.
                let hovered_link = window
                    .modifiers()
                    .secondary(cx)
                    .then(|| self.view.read(cx).hovered_link().cloned())
                    .flatten();
                let link = hovered_link
                    .as_ref()
                    .map(|link| (link, theme.colors().link_text_hover));

                // Only lay out the rows the parent shows, as inside a scrolling thread.
                let visible_bounds = window.content_mask().bounds.intersect(&dimensions.bounds);
                let (rects, batched_text_runs, block_element_rects) = if visible_bounds.size.height
                    <= px(0.)
                    || visible_bounds.size.width <= px(0.)
                {
                    (Vec::new(), Vec::new(), Vec::new())
                } else {
                    layout_grid(&frame, rows, &grid_style, &theme, link)
                };

                let match_rects = match_rects(
                    self.view.read(cx).find_matches(),
                    &frame,
                    first_row,
                    row_count,
                    &dimensions,
                );
                let selection_rects = selection_rects(&frame, first_row, row_count, &dimensions);

                let cursor_cell = frame.cursor.and_then(|cursor| {
                    let line = cursor.row.checked_sub(first_row)?;
                    (line < row_count).then_some((cursor, line))
                });
                let (ime_cursor_bounds, cursor) = match cursor_cell {
                    None => (None, None),
                    Some((cursor, line)) => {
                        let (text, columns) = character_at(&frame, cursor.row, cursor.column)
                            .unwrap_or_else(|| (" ".to_string(), 1));
                        let cursor_bounds = Bounds::new(
                            point(
                                (cell_width * cursor.column as f32).floor(),
                                (line_height * line as f32).floor(),
                            ),
                            size((cell_width * columns as f32).ceil(), line_height),
                        );
                        let shape = match cursor.shape {
                            _ if !self.focused => CursorKind::Hollow,
                            TerminalCursorShape::Block => CursorKind::Block,
                            TerminalCursorShape::Underline => CursorKind::Underline,
                            TerminalCursorShape::Bar => CursorKind::Bar,
                            TerminalCursorShape::HollowBlock => CursorKind::Hollow,
                        };
                        let text =
                            (shape == CursorKind::Block && !text.trim().is_empty()).then(|| {
                                window.text_system().shape_line(
                                    text.clone().into(),
                                    metrics.font_size,
                                    &[TextRun {
                                        len: text.len(),
                                        font: metrics.font.clone(),
                                        color: theme.colors().terminal_ansi_background,
                                        ..Default::default()
                                    }],
                                    None,
                                )
                            });
                        (
                            Some(cursor_bounds),
                            // Like Zed's embedded terminals, an inline one shows its cursor
                            // only while focused.
                            (frame.exited.is_none()
                                && (self.focused || self.mode == TerminalMode::Scrollable))
                                .then_some(CursorLayout {
                                    bounds: cursor_bounds,
                                    shape,
                                    color: player_color.cursor,
                                    text,
                                }),
                        )
                    }
                };

                LayoutState {
                    hitbox,
                    batched_text_runs,
                    block_element_rects,
                    rects,
                    match_rects,
                    match_color,
                    selection_rects,
                    selection_color: player_color.selection,
                    cursor,
                    ime_cursor_bounds,
                    background_color,
                    dimensions,
                    font: metrics.font,
                    font_size: metrics.font_size,
                    foreground: theme.colors().terminal_foreground,
                    over_link: hovered_link.is_some(),
                }
            },
        )
    }

    fn paint(
        &mut self,
        global_id: Option<&GlobalElementId>,
        inspector_id: Option<&gpui::InspectorElementId>,
        bounds: Bounds<Pixels>,
        _: &mut Self::RequestLayoutState,
        layout: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        window.with_content_mask(Some(ContentMask { bounds }), |window| {
            window.paint_quad(fill(bounds, layout.background_color));
            let origin = layout.dimensions.bounds.origin;
            let marked_text = self.view.read(cx).marked_text().map(str::to_string);
            let input_handler = TerminalInputHandler {
                view: self.view.clone(),
                cursor_bounds: layout.ime_cursor_bounds.map(|bounds| bounds + origin),
                cell_width: layout.dimensions.cell_width,
            };

            self.register_mouse_listeners(&layout.hitbox, window);
            let cursor_style = if layout.over_link {
                gpui::CursorStyle::PointingHand
            } else {
                gpui::CursorStyle::IBeam
            };
            window.set_cursor_style(cursor_style, &layout.hitbox);

            let cursor = layout.cursor.take();
            self.interactivity.paint(
                global_id,
                inspector_id,
                bounds,
                Some(&layout.hitbox),
                window,
                cx,
                |_, window, cx| {
                    window.handle_input(&self.focus, input_handler, cx);
                    window.on_key_event({
                        let view = self.view.clone();
                        move |event: &ModifiersChangedEvent, phase, window, cx| {
                            if phase != DispatchPhase::Bubble {
                                return;
                            }
                            view.update(cx, |view, cx| {
                                view.modifiers_changed(event.modifiers, window, cx)
                            });
                        }
                    });

                    for rect in &layout.rects {
                        rect.paint(origin, &layout.dimensions, window);
                    }
                    for search_match in &layout.match_rects {
                        window.paint_quad(fill(*search_match + origin, layout.match_color));
                    }
                    for selection in &layout.selection_rects {
                        window.paint_quad(fill(*selection + origin, layout.selection_color));
                    }
                    for batch in &layout.batched_text_runs {
                        batch.paint(origin, &layout.dimensions, layout.font_size, window, cx);
                    }
                    for block_element_rect in &layout.block_element_rects {
                        block_element_rect.paint(origin, &layout.dimensions, window);
                    }

                    if let Some(text_to_mark) = marked_text.as_ref().filter(|text| !text.is_empty())
                        && let Some(ime_bounds) = layout.ime_cursor_bounds
                    {
                        let ime_position = (ime_bounds + origin).origin;
                        let underline = UnderlineStyle {
                            color: Some(layout.foreground),
                            thickness: px(1.0),
                            wavy: false,
                        };
                        let shaped_line = window.text_system().shape_line(
                            text_to_mark.clone().into(),
                            layout.font_size,
                            &[TextRun {
                                len: text_to_mark.len(),
                                font: layout.font.clone(),
                                color: layout.foreground,
                                underline: Some(underline),
                                ..Default::default()
                            }],
                            None,
                        );
                        // Paint background to cover terminal text behind marked text
                        window.paint_quad(fill(
                            Bounds::new(
                                ime_position,
                                size(shaped_line.width, layout.dimensions.line_height),
                            ),
                            layout.background_color,
                        ));
                        shaped_line
                            .paint(
                                ime_position,
                                layout.dimensions.line_height,
                                gpui::TextAlign::Left,
                                None,
                                window,
                                cx,
                            )
                            .log_err();
                    }

                    if marked_text.is_none()
                        && let Some(cursor) = cursor
                    {
                        cursor.paint(origin, window, cx);
                    }
                },
            );
        });
    }
}

struct TerminalInputHandler {
    view: Entity<TerminalView>,
    cursor_bounds: Option<Bounds<Pixels>>,
    cell_width: Pixels,
}

impl InputHandler for TerminalInputHandler {
    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _: &mut Window,
        _: &mut App,
    ) -> Option<UTF16Selection> {
        // Always a valid selection, so the IME can place its window even in full-screen
        // programs, which still have a cursor.
        Some(UTF16Selection {
            range: 0..0,
            reversed: false,
        })
    }

    fn marked_text_range(
        &mut self,
        _window: &mut Window,
        cx: &mut App,
    ) -> Option<std::ops::Range<usize>> {
        self.view.read(cx).marked_text_range()
    }

    fn text_for_range(
        &mut self,
        _: std::ops::Range<usize>,
        _: &mut Option<std::ops::Range<usize>>,
        _: &mut Window,
        _: &mut App,
    ) -> Option<String> {
        None
    }

    fn replace_text_in_range(
        &mut self,
        _replacement_range: Option<std::ops::Range<usize>>,
        text: &str,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.view.update(cx, |view, cx| {
            view.clear_marked_text(cx);
            view.commit_text(text, cx);
        });
        window.invalidate_character_coordinates();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        _range_utf16: Option<std::ops::Range<usize>>,
        new_text: &str,
        _new_marked_range: Option<std::ops::Range<usize>>,
        _window: &mut Window,
        cx: &mut App,
    ) {
        self.view.update(cx, |view, cx| {
            view.set_marked_text(new_text.to_string(), cx)
        });
    }

    fn unmark_text(&mut self, _window: &mut Window, cx: &mut App) {
        self.view.update(cx, |view, cx| view.clear_marked_text(cx));
    }

    fn bounds_for_range(
        &mut self,
        range_utf16: std::ops::Range<usize>,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Option<Bounds<Pixels>> {
        let mut bounds = self.cursor_bounds?;
        bounds.origin.x += self.cell_width * range_utf16.start as f32;
        Some(bounds)
    }

    fn apple_press_and_hold_enabled(&mut self) -> bool {
        false
    }

    fn character_index_for_point(
        &mut self,
        _point: Point<Pixels>,
        _window: &mut Window,
        _cx: &mut App,
    ) -> Option<usize> {
        None
    }
}

#[cfg(test)]
mod tests;
