//! What markup draws in the viewer: the marks over the image, the field a label or note is
//! typed in, and the toolbar.

use gpui::{
    FontWeight, Hsla, LineCap, LineJoin, MouseButton, PathBuilder, PathStyle, Pixels, Point,
    StrokeOptions, canvas, point,
};
use ui::{Tooltip, prelude::*};

use super::{
    MARKUP_TEXT_KEY_CONTEXT, Markup, MarkupColor, MarkupTool, PIN_TEXT_SIZE, Shape,
    TEXT_LINE_HEIGHT, arrow_head,
};
use crate::attachment_image::ImageViewer;

impl Markup {
    /// The marks drawn over the image, `scale` points of the screen to its pixel, in an
    /// element the image's size.
    pub fn render_marks(&self, scale: f32) -> Div {
        let typed_label = self.typing.as_ref().and_then(|typing| {
            self.marks
                .get(typing.index)
                .filter(|mark| matches!(mark.shape, Shape::Text { .. }))
                .map(|_| typing.index)
        });
        let screen = move |at: Point<f32>| point(px(at.x * scale), px(at.y * scale));
        // Lines: each mark's strokes, in the window once the canvas knows where it is.
        let mut lines: Vec<(Vec<Vec<Point<Pixels>>>, Pixels, Hsla)> = Vec::new();
        let mut labels = Vec::new();
        let mut note_number = 0;
        for (index, mark) in self.marks.iter().enumerate() {
            let color = mark.color.hsla();
            let width = px(mark.line_width() * scale);
            match &mark.shape {
                Shape::Pen(points) if points.len() == 1 => {
                    let center = screen(points[0]);
                    labels.push(
                        div()
                            .absolute()
                            .left(center.x - width * 0.5)
                            .top(center.y - width * 0.5)
                            .size(width)
                            .rounded_full()
                            .bg(color)
                            .into_any_element(),
                    );
                }
                Shape::Pen(points) => lines.push((
                    vec![points.iter().copied().map(screen).collect()],
                    width,
                    color,
                )),
                Shape::Rectangle { from, to } => {
                    let corners = [*from, point(to.x, from.y), *to, point(from.x, to.y), *from];
                    lines.push((vec![corners.map(screen).to_vec()], width, color));
                }
                Shape::Arrow { from, to } => {
                    let [left, right] = arrow_head(*from, *to, mark.unit);
                    lines.push((
                        vec![
                            vec![screen(*from), screen(*to)],
                            vec![screen(left), screen(*to), screen(right)],
                        ],
                        width,
                        color,
                    ));
                }
                Shape::Text { at, text } => {
                    if typed_label == Some(index) {
                        continue;
                    }
                    let size = mark.text_size() * scale;
                    let at = screen(*at);
                    labels.push(
                        div()
                            .absolute()
                            .left(at.x)
                            .top(at.y)
                            .whitespace_nowrap()
                            .text_size(px(size))
                            .line_height(px(size * TEXT_LINE_HEIGHT))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(color)
                            .child(text.clone())
                            .into_any_element(),
                    );
                }
                Shape::Note { at, .. } => {
                    note_number += 1;
                    let radius = px(mark.pin_radius() * scale);
                    let center = screen(*at);
                    labels.push(
                        render_pin(
                            note_number,
                            mark.color,
                            radius * 2.,
                            PIN_TEXT_SIZE * mark.unit * scale,
                        )
                        .absolute()
                        .left(center.x - radius)
                        .top(center.y - radius)
                        .debug_selector(move || format!("image-markup-pin-{note_number}"))
                        .into_any_element(),
                    );
                }
            }
        }
        div()
            .debug_selector(|| "image-markup-marks".into())
            .child(
                canvas(
                    |_, _, _| {},
                    move |bounds, _, window, _| {
                        for (strokes, width, color) in lines {
                            let options = StrokeOptions {
                                line_width: f32::from(width),
                                line_cap: LineCap::Round,
                                line_join: LineJoin::Round,
                                ..StrokeOptions::default()
                            };
                            let mut path =
                                PathBuilder::stroke(width).with_style(PathStyle::Stroke(options));
                            for stroke in strokes {
                                let mut points = stroke.into_iter();
                                let Some(first) = points.next() else {
                                    continue;
                                };
                                path.move_to(bounds.origin + first);
                                for point in points {
                                    path.line_to(bounds.origin + point);
                                }
                            }
                            match path.build() {
                                Ok(path) => window.paint_path(path, color),
                                Err(error) => log::error!("failed to draw a mark: {error}"),
                            }
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .children(labels)
    }

    /// The field a label or note is typed in, over the image whose top left is at `origin` in
    /// the element it's drawn in, `scale` points of the screen to its pixel.
    pub fn render_typing(
        &self,
        origin: Point<Pixels>,
        scale: f32,
        cx: &Context<ImageViewer>,
    ) -> Option<AnyElement> {
        let typing = self.typing.as_ref()?;
        let mark = self.marks.get(typing.index)?;
        let colors = cx.theme().colors();
        let field = div()
            .key_context(MARKUP_TEXT_KEY_CONTEXT)
            .debug_selector(|| "image-markup-typing".into())
            .on_action(cx.listener(|viewer, _: &menu::Confirm, window, cx| {
                viewer.end_typing(true, window, cx);
            }))
            .on_action(cx.listener(|viewer, _: &menu::Cancel, window, cx| {
                viewer.end_typing(false, window, cx);
            }))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
        match &mark.shape {
            Shape::Text { at, .. } => {
                let size = mark.text_size() * scale;
                Some(
                    field
                        .absolute()
                        .left(origin.x + px(at.x * scale) - px(5.))
                        .top(origin.y + px(at.y * scale) - px(3.))
                        .min_w(px(160.))
                        .px(px(4.))
                        .py(px(2.))
                        .rounded_sm()
                        .border_1()
                        .border_color(mark.color.hsla().opacity(0.7))
                        .bg(gpui::black().opacity(0.25))
                        .text_size(px(size))
                        .line_height(px(size * TEXT_LINE_HEIGHT))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(mark.color.hsla())
                        .child(typing.input.clone())
                        .into_any_element(),
                )
            }
            Shape::Note { at, .. } => {
                let number = self.marks[..=typing.index]
                    .iter()
                    .filter(|mark| matches!(mark.shape, Shape::Note { .. }))
                    .count();
                let pin = px(mark.pin_radius() * scale);
                Some(
                    field
                        .absolute()
                        .left(origin.x + px(at.x * scale) + pin + px(6.))
                        .top(origin.y + px(at.y * scale) - px(12.))
                        .w(px(240.))
                        .p_2()
                        .flex()
                        .flex_col()
                        .gap_1p5()
                        .rounded_md()
                        .border_1()
                        .border_color(colors.border)
                        .bg(colors.elevated_surface_background)
                        .shadow_md()
                        .child(
                            h_flex()
                                .gap_1()
                                .child(render_pin(number, mark.color, px(16.), 10.))
                                .child(
                                    Label::new("Note")
                                        .size(LabelSize::Small)
                                        .color(Color::Muted),
                                ),
                        )
                        .child(
                            div()
                                .px_1p5()
                                .py_0p5()
                                .rounded_sm()
                                .border_1()
                                .border_color(colors.border)
                                .bg(colors.editor_background)
                                .text_sm()
                                .text_color(colors.text)
                                .child(typing.input.clone()),
                        )
                        .into_any_element(),
                )
            }
            _ => None,
        }
    }

    /// The tools, the colors, Undo, Redo and the eraser, then Cancel and Done.
    pub fn render_toolbar(&self, cx: &Context<ImageViewer>) -> Div {
        let colors = cx.theme().colors();
        let separator = || div().mx(px(3.)).w(px(1.)).h(px(16.)).bg(colors.border);
        let tool_button = |tool: MarkupTool, cx: &Context<ImageViewer>| {
            IconButton::new(tool.id(), tool.icon())
                .icon_size(IconSize::Small)
                .toggle_state(self.tool == tool)
                .tooltip(Tooltip::text(tool.label()))
                .on_click(cx.listener(move |viewer, _, window, cx| {
                    viewer.set_markup_tool(tool, window, cx);
                }))
        };
        let color_buttons = MarkupColor::ALL.map(|color| {
            let is_picked = self.color == color;
            div()
                .id(color.id())
                .debug_selector(move || color.id().into())
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_1()
                .border_color(if is_picked {
                    colors.text
                } else {
                    gpui::transparent_black()
                })
                .cursor_pointer()
                .child(div().size(px(14.)).rounded_full().bg(color.hsla()))
                .tooltip(Tooltip::text(color.label()))
                .on_click(cx.listener(move |viewer, _, _, cx| {
                    viewer.set_markup_color(color, cx);
                }))
        });
        h_flex()
            .debug_selector(|| "image-markup-toolbar".into())
            .gap_0p5()
            .p_1()
            .rounded_lg()
            .border_1()
            .border_color(colors.border)
            .bg(colors.elevated_surface_background)
            .shadow_lg()
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .children(MarkupTool::DRAWING.map(|tool| tool_button(tool, cx)))
            .child(separator())
            .child(h_flex().gap_0p5().px_1().children(color_buttons))
            .child(separator())
            .child(
                IconButton::new("image-markup-undo", IconName::Undo)
                    .icon_size(IconSize::Small)
                    .disabled(self.undo.is_empty())
                    .tooltip(Tooltip::text("Undo"))
                    .on_click(cx.listener(|viewer, _, window, cx| viewer.undo_mark(window, cx))),
            )
            .child(
                IconButton::new("image-markup-redo", IconName::Redo)
                    .icon_size(IconSize::Small)
                    .disabled(self.redo.is_empty())
                    .tooltip(Tooltip::text("Redo"))
                    .on_click(cx.listener(|viewer, _, window, cx| viewer.redo_mark(window, cx))),
            )
            .child(tool_button(MarkupTool::Eraser, cx))
            .child(separator())
            .child(
                Button::new("image-markup-cancel", "Cancel")
                    .label_size(LabelSize::Small)
                    .on_click(cx.listener(|viewer, _, window, cx| {
                        viewer.cancel_markup(window, cx);
                    })),
            )
            .child(
                Button::new("image-markup-done", "Done")
                    .label_size(LabelSize::Small)
                    .style(ButtonStyle::Filled)
                    .on_click(cx.listener(|viewer, _, window, cx| {
                        viewer.finish_markup(window, cx);
                    })),
            )
    }
}

/// A numbered note's pin.
fn render_pin(number: usize, color: MarkupColor, diameter: Pixels, text_size: f32) -> Div {
    div()
        .size(diameter)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(color.hsla())
        .text_size(px(text_size))
        .line_height(px(text_size))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(gpui::rgb(color.number_rgb()))
        .child(number.to_string())
}
