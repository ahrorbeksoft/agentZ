//! A file's lines as drawn: numbered, colored, wrapped to the panel's width, the selected ones
//! in the theme's selection color, with a bar at the left of those the thread added or
//! changed. Only the rows in view are drawn, and wrapping is worked out again only when the
//! width, the text size or the file changes.

use std::ops::Range;

use agentz_protocol::diff::FileChanges;
use gpui::{
    AnyElement, Context, FontId, HighlightStyle, Hsla, MouseButton, Pixels, ScrollStrategy, Size,
    StyledText, TouchPhase, Window, combine_highlights, container_query, point, uniform_list,
};
use ui::{WithScrollbar as _, prelude::*};

use super::FileViewer;
use super::text::{CharWidths, FileText, Rows, TAB};
use crate::touch_pan::long_press_layer;

/// The numbers' column, wider for a file of many lines.
const GUTTER_WIDTH: Pixels = px(46.);
/// Between a number and its line.
const GUTTER_PADDING: Pixels = px(16.);
/// Left of the longest number.
const GUTTER_MARGIN: Pixels = px(8.);
/// Right of the text.
const END_PADDING: Pixels = px(20.);
const CHANGE_BAR_WIDTH: Pixels = px(3.);

/// The file's rows for the width they were last drawn in.
pub(super) struct Layout {
    text: FileText,
    font: FontId,
    font_size: Pixels,
    width: Pixels,
    pub(super) rows: Rows,
    widths: CharWidths,
    pub(super) line_height: Pixels,
    gutter: Pixels,
}

impl Layout {
    fn indent(&self) -> Pixels {
        self.widths.cell() * 2.
    }
}

impl FileViewer {
    pub(super) fn render_lines(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let viewer = cx.entity();
        div()
            .id("file-viewer-scroll")
            .size_full()
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|this, _, _, _| this.end_selection()),
            )
            // The rows depend on the width, which is only known once the panel is laid out.
            .child(container_query(move |size, window, cx| {
                viewer.update(cx, |this, cx| {
                    this.lay_out(size, window, cx);
                    this.render_rows(cx)
                })
            }))
            .vertical_scrollbar_for(&self.scroll, window, cx)
            .into_any_element()
    }

    /// Wraps the file to the width, keeping the line at the top there, and scrolls to what's
    /// to be revealed.
    fn lay_out(&mut self, size: Size<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(text) = self.text().cloned() else {
            return;
        };
        if let Some(colors) = &mut self.colors {
            colors.follow_theme(cx);
        }
        let rem_size = window.rem_size();
        let font_size = rems_from_px(12.5_f32).to_pixels(rem_size);
        let text_system = cx.text_system().clone();
        let font = text_system.resolve_font(theme::theme_settings(cx).buffer_font(cx));
        let is_current = self.layout.as_ref().is_some_and(|layout| {
            layout.width == size.width
                && layout.font == font
                && layout.font_size == font_size
                && layout.text.is_same(&text)
        });
        if !is_current {
            let top = self.top_row();
            let mut widths = match self.layout.take() {
                Some(layout) if layout.font == font && layout.font_size == font_size => {
                    layout.widths
                }
                _ => CharWidths::new(text_system, font, font_size),
            };
            let digits = text.line_count().to_string().len() as f32;
            let gutter = GUTTER_WIDTH.max(GUTTER_MARGIN + widths.cell() * digits + GUTTER_PADDING);
            let indent = widths.cell() * 2.;
            let room = (size.width - gutter - END_PADDING).max(widths.cell() * 8.);
            let line_height = px(f32::from(rems_from_px(21_f32).to_pixels(rem_size)).round());
            let rows = Rows::new(&text, room, indent, &mut widths);
            if let Some((line, at, past)) = top {
                let row = rows.index_of(line.min(text.line_count() - 1), at);
                let offset = self.scroll.0.borrow().base_handle.offset();
                let y = -line_height * (row as f32 + past);
                self.scroll
                    .0
                    .borrow()
                    .base_handle
                    .set_offset(point(offset.x, y));
            }
            self.layout = Some(Layout {
                text,
                font,
                font_size,
                width: size.width,
                rows,
                widths,
                line_height,
                gutter,
            });
        }
        if let Some((line, at)) = self.reveal.take()
            && let Some(layout) = &self.layout
        {
            self.scroll
                .scroll_to_item(layout.rows.index_of(line, at), ScrollStrategy::Center);
        }
    }

    /// The row at the top: its line, where it starts there, and how much of it is scrolled
    /// past, in rows.
    pub(super) fn top_row(&self) -> Option<(usize, usize, f32)> {
        let layout = self.layout.as_ref()?;
        let offset = self.scroll.0.borrow().base_handle.offset().y;
        let rows = (-offset / layout.line_height).max(0.);
        let row = layout.rows.get(rows as usize)?;
        Some((row.line as usize, row.start as usize, rows.fract()))
    }

    fn render_rows(&self, cx: &mut Context<Self>) -> AnyElement {
        let count = self.layout.as_ref().map_or(0, |layout| layout.rows.len());
        let render = cx.processor(move |this, range: Range<usize>, window, cx| {
            let is_touch = crate::responsive::is_touch_layout(window);
            range
                .filter_map(|index| this.render_row(index, is_touch, cx))
                .collect::<Vec<_>>()
        });
        uniform_list("file-viewer-lines", count, render)
            .size_full()
            .py(px(10.))
            .track_scroll(&self.scroll)
            .into_any_element()
    }

    fn render_row(
        &self,
        index: usize,
        is_touch: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let layout = self.layout.as_ref()?;
        let row = layout.rows.get(index)?;
        let line = row.line as usize;
        let line_range = layout.text.line_range(line);
        let range = layout.rows.range(index, line_range.len());
        let content = &layout.text.line(line)[range.clone()];
        let is_first = row.start == 0;
        let colors = cx.theme().colors();
        let is_selected = self
            .selection
            .is_some_and(|selection| selection.range().contains(&line));
        let syntax = match &self.colors {
            Some(colors) => {
                colors.in_range(line_range.start + range.start..line_range.start + range.end)
            }
            None => Vec::new(),
        };
        let found = self
            .matches_in(line, &range)
            .into_iter()
            .map(|(range, is_current)| {
                let color = if is_current {
                    colors.search_active_match_background
                } else {
                    colors.search_match_background
                };
                let style = HighlightStyle {
                    background_color: Some(color),
                    ..Default::default()
                };
                (range, style)
            });
        let (shown, highlights) =
            with_tabs_as_spaces(content, combine_highlights(syntax, found).collect());
        let start = row.start;
        Some(
            h_flex()
                .id(("file-viewer-row", index))
                .debug_selector(move || match start {
                    0 => format!("file-line-{}", line + 1),
                    start => format!("file-line-{}-from-{start}", line + 1),
                })
                .relative()
                .h(layout.line_height)
                .w_full()
                .font_buffer(cx)
                .text_size(layout.font_size)
                .line_height(layout.line_height)
                .when(is_selected, |row| {
                    row.bg(cx.theme().players().local().selection)
                })
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                        window.focus(&this.focus_handle, cx);
                        this.start_selection(line, event.modifiers.shift, cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                        cx.stop_propagation();
                        this.open_line_menu(line, event.position, false, window, cx);
                    }),
                )
                .when(is_touch, |row| {
                    let viewer = cx.weak_entity();
                    row.child(long_press_layer(move |event, _, window, cx| {
                        if event.phase != TouchPhase::Started || window.default_prevented() {
                            return;
                        }
                        // Taken, it neither scrolls nor ends as a click.
                        window.prevent_default();
                        cx.stop_propagation();
                        viewer
                            .update(cx, |this, cx| {
                                this.open_line_menu(line, event.start_position, true, window, cx)
                            })
                            .ok();
                    }))
                })
                .on_mouse_move(
                    cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                        if event.pressed_button == Some(MouseButton::Left) {
                            this.extend_selection(line, cx);
                        } else {
                            this.end_selection();
                        }
                    }),
                )
                .on_mouse_up(
                    MouseButton::Left,
                    cx.listener(|this, _, _, _| this.end_selection()),
                )
                .children(self.change_color(line, cx).map(|color| {
                    div()
                        .debug_selector(move || format!("file-change-{}", line + 1))
                        .absolute()
                        .left_0()
                        .top_0()
                        .w(CHANGE_BAR_WIDTH)
                        .h_full()
                        .bg(color)
                }))
                .child(
                    div()
                        .flex_none()
                        .w(layout.gutter)
                        .pr(GUTTER_PADDING)
                        .text_right()
                        .text_color(if is_selected {
                            colors.editor_active_line_number
                        } else {
                            colors.editor_line_number
                        })
                        .when(is_first, |number| number.child((line + 1).to_string())),
                )
                .child(
                    div()
                        .flex_none()
                        .whitespace_nowrap()
                        .when(!is_first, |text| text.pl(layout.indent()))
                        .text_color(colors.editor_foreground)
                        .child(StyledText::new(shown).with_highlights(highlights)),
                )
                .into_any_element(),
        )
    }

    /// The bar beside a line the thread added or changed.
    fn change_color(&self, line: usize, cx: &App) -> Option<Hsla> {
        let colors = cx.theme().colors();
        match line_change(self.changes.as_ref()?, line as u32)? {
            LineChange::Added => Some(colors.version_control_added),
            LineChange::Changed => Some(colors.version_control_modified),
        }
    }
}

#[derive(Debug, PartialEq)]
pub(super) enum LineChange {
    Added,
    Changed,
}

pub(super) fn line_change(changes: &FileChanges, line: u32) -> Option<LineChange> {
    // Both are in the file's order.
    let has = |ranges: &[Range<u32>]| {
        ranges
            .get(ranges.partition_point(|range| range.end <= line))
            .is_some_and(|range| range.contains(&line))
    };
    if changes.is_new || has(&changes.added) {
        Some(LineChange::Added)
    } else {
        has(&changes.changed).then_some(LineChange::Changed)
    }
}

type Highlighted = Vec<(Range<usize>, HighlightStyle)>;

/// A row as shown, its tabs as spaces, with its colors moved to match.
fn with_tabs_as_spaces(content: &str, highlights: Highlighted) -> (SharedString, Highlighted) {
    if !content.contains('\t') {
        return (content.to_string().into(), highlights);
    }
    let shift = |at: usize| at + content[..at].matches('\t').count() * (TAB.len() - 1);
    let highlights = highlights
        .into_iter()
        .map(|(range, style)| (shift(range.start)..shift(range.end), style))
        .collect();
    (content.replace('\t', TAB).into(), highlights)
}
