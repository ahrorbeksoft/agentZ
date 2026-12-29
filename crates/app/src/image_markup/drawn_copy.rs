//! The copy of a marked-up image the agent gets: the marks as an SVG, drawn into the image's
//! own pixels.

use std::io::Cursor;

use anyhow::Context as _;
use gpui::{DevicePixels, SvgRenderer, SvgSize, size};

use crate::attachment_image::decode_upright;

use super::{Mark, PIN_TEXT_SIZE, Shape, TEXT_LINE_HEIGHT, arrow_head};

fn xml_escape(text: &str) -> String {
    let mut escaped = String::with_capacity(text.len());
    for character in text.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            character => escaped.push(character),
        }
    }
    escaped
}

/// The marks as an SVG of the image's size, to draw over it.
fn marks_svg(marks: &[Mark], width: u32, height: u32) -> String {
    let mut svg = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="0 0 {width} {height}">"#
    );
    let mut note_number = 0;
    for mark in marks {
        let color = format!("#{:06x}", mark.color.rgb());
        let stroke = format!(
            r#"fill="none" stroke="{color}" stroke-width="{}" stroke-linecap="round" stroke-linejoin="round""#,
            mark.line_width()
        );
        match &mark.shape {
            Shape::Pen(points) => match points.as_slice() {
                [] => {}
                [only] => svg.push_str(&format!(
                    r#"<circle cx="{}" cy="{}" r="{}" fill="{color}"/>"#,
                    only.x,
                    only.y,
                    mark.line_width() * 0.5
                )),
                [first, rest @ ..] => {
                    let mut path = format!("M{} {}", first.x, first.y);
                    for point in rest {
                        path.push_str(&format!(" L{} {}", point.x, point.y));
                    }
                    svg.push_str(&format!(r#"<path d="{path}" {stroke}/>"#));
                }
            },
            Shape::Rectangle { from, to } => svg.push_str(&format!(
                r#"<rect x="{}" y="{}" width="{}" height="{}" {stroke}/>"#,
                from.x.min(to.x),
                from.y.min(to.y),
                (from.x - to.x).abs(),
                (from.y - to.y).abs()
            )),
            Shape::Arrow { from, to } => {
                let [left, right] = arrow_head(*from, *to, mark.unit);
                svg.push_str(&format!(
                    r#"<path d="M{} {} L{} {} M{} {} L{} {} L{} {}" {stroke}/>"#,
                    from.x, from.y, to.x, to.y, left.x, left.y, to.x, to.y, right.x, right.y
                ));
            }
            Shape::Text { at, text } => {
                let size = mark.text_size();
                svg.push_str(&format!(
                    r#"<text x="{}" y="{}" font-family="IBM Plex Sans, sans-serif" font-size="{size}" font-weight="600" dominant-baseline="central" fill="{color}">{}</text>"#,
                    at.x,
                    at.y + size * TEXT_LINE_HEIGHT * 0.5,
                    xml_escape(text)
                ));
            }
            Shape::Note { at, .. } => {
                note_number += 1;
                svg.push_str(&format!(
                    r#"<circle cx="{}" cy="{}" r="{}" fill="{color}"/><text x="{}" y="{}" font-family="IBM Plex Sans, sans-serif" font-size="{}" font-weight="600" text-anchor="middle" dominant-baseline="central" fill="{}">{note_number}</text>"#,
                    at.x,
                    at.y,
                    mark.pin_radius(),
                    at.x,
                    at.y,
                    PIN_TEXT_SIZE * mark.unit,
                    format_args!("#{:06x}", mark.color.number_rgb()),
                ));
            }
        }
    }
    svg.push_str("</svg>");
    svg
}

/// The image (its file's bytes) with the marks drawn in, as a PNG.
pub(crate) fn draw_marks(
    original: &[u8],
    marks: &[Mark],
    svg_renderer: &SvgRenderer,
) -> anyhow::Result<Vec<u8>> {
    // The marks are where they were drawn, on the image turned upright.
    let reader = image::ImageReader::new(Cursor::new(original))
        .with_guessed_format()
        .context("reading the image")?;
    let mut image = decode_upright(reader)?.into_rgba8();
    let (width, height) = image.dimensions();
    let svg = marks_svg(marks, width, height);
    let tree = svg_renderer
        .parse_svg(svg.as_bytes())
        .context("reading the marks")?;
    let drawn = svg_renderer
        .render_parsed(
            &tree,
            SvgSize::ExactSize(size(
                DevicePixels(width as i32),
                DevicePixels(height as i32),
            )),
        )
        .context("drawing the marks")?;
    let drawn_size = drawn.size(0);
    let mut pixels = drawn
        .as_bytes(0)
        .context("the drawn marks have no pixels")?
        .to_vec();
    // GPUI keeps images as BGRA.
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let marks_image = image::RgbaImage::from_raw(
        drawn_size.width.0 as u32,
        drawn_size.height.0 as u32,
        pixels,
    )
    .context("the drawn marks' size")?;
    // GPUI draws an SVG no larger than 8192 pixels a side.
    let marks_image = if marks_image.dimensions() == (width, height) {
        marks_image
    } else {
        image::imageops::resize(
            &marks_image,
            width,
            height,
            image::imageops::FilterType::Triangle,
        )
    };
    image::imageops::overlay(&mut image, &marks_image, 0, 0);
    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .context("encoding the marked-up image")?;
    Ok(png)
}
