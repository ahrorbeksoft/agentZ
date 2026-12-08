//! Marking up an image in the composer before it's sent, as macOS Quick Look's Markup does
//! (`design/composer-2/decisions.md`, topics 4 to 6). The marks stay apart from the image, in
//! its own pixels, so they can be moved, erased or undone until the message goes. The agent
//! gets a copy with them drawn in ([`draw_marks`]), and the numbered notes as text
//! ([`notes_text`]).

use std::collections::HashMap;

use agentz_protocol::attachments::AttachmentId;
use gpui::{App, Entity, Global, Hsla, Point, Subscription, point};
use text_input::TextInput;
use ui::prelude::*;

use crate::attachment_image::AttachmentImage;

mod drawn_copy;
mod editing;
mod rendering;

pub(crate) use drawn_copy::draw_marks;

/// The key context of the field a label or note is typed in.
pub(crate) const MARKUP_TEXT_KEY_CONTEXT: &str = "ImageMarkupText";

/// Sizes in points of the screen, at the zoom a mark was made at.
const LINE_WIDTH: f32 = 3.;
const TEXT_SIZE: f32 = 16.;
const TEXT_LINE_HEIGHT: f32 = 1.25;
const PIN_SIZE: f32 = 20.;
const PIN_TEXT_SIZE: f32 = 11.;
const ARROW_HEAD: f32 = 14.;
/// How near a press must be to a mark to pick it, in points of the screen.
const PICK_DISTANCE: f32 = 6.;
/// How far a rectangle or arrow must be dragged to be kept, in points of the screen.
const SMALLEST_SHAPE: f32 = 3.;

/// What a press on the image does while marking up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum MarkupTool {
    Pen,
    Rectangle,
    Arrow,
    Text,
    Note,
    Eraser,
}

impl MarkupTool {
    /// The tools that make marks, in the toolbar's order.
    pub const DRAWING: [MarkupTool; 5] = [
        MarkupTool::Pen,
        MarkupTool::Rectangle,
        MarkupTool::Arrow,
        MarkupTool::Text,
        MarkupTool::Note,
    ];

    fn icon(self) -> IconName {
        match self {
            MarkupTool::Pen => IconName::Pencil,
            MarkupTool::Rectangle => IconName::Square,
            MarkupTool::Arrow => IconName::ArrowUpRight,
            MarkupTool::Text => IconName::Font,
            MarkupTool::Note => IconName::Chat,
            MarkupTool::Eraser => IconName::Eraser,
        }
    }

    fn label(self) -> &'static str {
        match self {
            MarkupTool::Pen => "Pen",
            MarkupTool::Rectangle => "Rectangle",
            MarkupTool::Arrow => "Arrow",
            MarkupTool::Text => "Text",
            MarkupTool::Note => "Numbered Note",
            MarkupTool::Eraser => "Eraser",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            MarkupTool::Pen => "image-markup-pen",
            MarkupTool::Rectangle => "image-markup-rectangle",
            MarkupTool::Arrow => "image-markup-arrow",
            MarkupTool::Text => "image-markup-text",
            MarkupTool::Note => "image-markup-note",
            MarkupTool::Eraser => "image-markup-eraser",
        }
    }
}

/// macOS Markup's colors, as the round's mocks have them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum MarkupColor {
    #[default]
    Red,
    Yellow,
    Blue,
    Green,
    White,
}

impl MarkupColor {
    pub const ALL: [MarkupColor; 5] = [
        MarkupColor::Red,
        MarkupColor::Yellow,
        MarkupColor::Blue,
        MarkupColor::Green,
        MarkupColor::White,
    ];

    fn rgb(self) -> u32 {
        match self {
            MarkupColor::Red => 0xff453a,
            MarkupColor::Yellow => 0xffd60a,
            MarkupColor::Blue => 0x0a84ff,
            MarkupColor::Green => 0x30d158,
            MarkupColor::White => 0xf5f5f7,
        }
    }

    /// What a pin's number is in, to read on the pin.
    fn number_rgb(self) -> u32 {
        match self {
            MarkupColor::Red | MarkupColor::Blue => 0xffffff,
            MarkupColor::Yellow | MarkupColor::Green | MarkupColor::White => 0x1d1d1f,
        }
    }

    fn hsla(self) -> Hsla {
        gpui::rgb(self.rgb()).into()
    }

    fn label(self) -> &'static str {
        match self {
            MarkupColor::Red => "Red",
            MarkupColor::Yellow => "Yellow",
            MarkupColor::Blue => "Blue",
            MarkupColor::Green => "Green",
            MarkupColor::White => "White",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            MarkupColor::Red => "image-markup-red",
            MarkupColor::Yellow => "image-markup-yellow",
            MarkupColor::Blue => "image-markup-blue",
            MarkupColor::Green => "image-markup-green",
            MarkupColor::White => "image-markup-white",
        }
    }
}

/// A mark, in the image's own pixels, so it stays where it was put at any zoom.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Mark {
    pub shape: Shape,
    pub color: MarkupColor,
    /// How many of the image's pixels a point of the screen was when it was made, which its
    /// line and text are sized in: it's drawn in as it was seen.
    pub unit: f32,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Shape {
    Pen(Vec<Point<f32>>),
    Rectangle {
        from: Point<f32>,
        to: Point<f32>,
    },
    /// From its tail to its point.
    Arrow {
        from: Point<f32>,
        to: Point<f32>,
    },
    /// A label, from its top left.
    Text {
        at: Point<f32>,
        text: String,
    },
    /// A numbered pin, at its center. Only the pin is drawn; the note goes with the message as
    /// text.
    Note {
        at: Point<f32>,
        text: String,
    },
}

impl Mark {
    pub fn new(shape: Shape, color: MarkupColor, unit: f32) -> Self {
        Self { shape, color, unit }
    }

    fn line_width(&self) -> f32 {
        LINE_WIDTH * self.unit
    }

    fn text_size(&self) -> f32 {
        TEXT_SIZE * self.unit
    }

    fn pin_radius(&self) -> f32 {
        PIN_SIZE * 0.5 * self.unit
    }

    /// A label's box, guessed from its length, since it's drawn by GPUI and by the SVG renderer
    /// with fonts that differ a little.
    fn text_box(&self, at: Point<f32>, text: &str) -> (Point<f32>, Point<f32>) {
        let size = self.text_size();
        let width = size * 0.6 * text.chars().count().max(1) as f32;
        (at, point(at.x + width, at.y + size * TEXT_LINE_HEIGHT))
    }

    /// How far `at` is from what's drawn of the mark, in the image's pixels.
    pub fn distance(&self, at: Point<f32>) -> f32 {
        let line = self.line_width() * 0.5;
        match &self.shape {
            Shape::Pen(points) => {
                let nearest = match points.as_slice() {
                    [] => f32::INFINITY,
                    [only] => distance(at, *only),
                    points => points
                        .windows(2)
                        .map(|pair| segment_distance(at, pair[0], pair[1]))
                        .fold(f32::INFINITY, f32::min),
                };
                (nearest - line).max(0.)
            }
            Shape::Rectangle { from, to } => {
                let corners = [*from, point(to.x, from.y), *to, point(from.x, to.y), *from];
                let nearest = corners
                    .windows(2)
                    .map(|pair| segment_distance(at, pair[0], pair[1]))
                    .fold(f32::INFINITY, f32::min);
                (nearest - line).max(0.)
            }
            Shape::Arrow { from, to } => {
                let [left, right] = arrow_head(*from, *to, self.unit);
                let nearest = segment_distance(at, *from, *to)
                    .min(segment_distance(at, left, *to))
                    .min(segment_distance(at, right, *to));
                (nearest - line).max(0.)
            }
            Shape::Text { at: origin, text } => {
                let (start, end) = self.text_box(*origin, text);
                let dx = (start.x - at.x).max(at.x - end.x).max(0.);
                let dy = (start.y - at.y).max(at.y - end.y).max(0.);
                dx.hypot(dy)
            }
            Shape::Note { at: center, .. } => (distance(at, *center) - self.pin_radius()).max(0.),
        }
    }

    fn translate(&mut self, by: Point<f32>) {
        let shift = |point: &mut Point<f32>| *point = *point + by;
        match &mut self.shape {
            Shape::Pen(points) => points.iter_mut().for_each(shift),
            Shape::Rectangle { from, to } | Shape::Arrow { from, to } => {
                shift(from);
                shift(to);
            }
            Shape::Text { at, .. } | Shape::Note { at, .. } => shift(at),
        }
    }

    /// Whether it's too small to have been meant: a click with the rectangle or the arrow, or
    /// a label or note left empty.
    fn is_empty(&self) -> bool {
        match &self.shape {
            Shape::Pen(points) => points.is_empty(),
            Shape::Rectangle { from, to } => {
                (from.x - to.x).abs().max((from.y - to.y).abs()) < SMALLEST_SHAPE * self.unit
            }
            Shape::Arrow { from, to } => distance(*from, *to) < SMALLEST_SHAPE * self.unit,
            Shape::Text { text, .. } | Shape::Note { text, .. } => text.trim().is_empty(),
        }
    }

    fn text_mut(&mut self) -> Option<&mut String> {
        match &mut self.shape {
            Shape::Text { text, .. } | Shape::Note { text, .. } => Some(text),
            _ => None,
        }
    }
}

fn distance(a: Point<f32>, b: Point<f32>) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

fn segment_distance(at: Point<f32>, start: Point<f32>, end: Point<f32>) -> f32 {
    let along = point(end.x - start.x, end.y - start.y);
    let length = along.x * along.x + along.y * along.y;
    if length == 0. {
        return distance(at, start);
    }
    let t = (((at.x - start.x) * along.x + (at.y - start.y) * along.y) / length).clamp(0., 1.);
    distance(at, point(start.x + along.x * t, start.y + along.y * t))
}

/// The ends of an arrow's two head strokes, which go back from its point on either side.
fn arrow_head(from: Point<f32>, to: Point<f32>, unit: f32) -> [Point<f32>; 2] {
    let length = (ARROW_HEAD * unit).min(distance(from, to) * 0.6);
    let angle = (from.y - to.y).atan2(from.x - to.x);
    let spread = 0.5_f32;
    [angle + spread, angle - spread]
        .map(|side| point(to.x + length * side.cos(), to.y + length * side.sin()))
}

/// The notes' texts, in the order their pins are numbered.
pub(crate) fn notes(marks: &[Mark]) -> Vec<String> {
    marks
        .iter()
        .filter_map(|mark| match &mark.shape {
            Shape::Note { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// The notes of a message's images (each image's, in its order in the message) as the text that
/// goes after it, as t3code sends an annotation's comment with its screenshot: "1: Make this
/// full width", under the image's place in the message when more than one image has notes.
pub(crate) fn notes_text(images: &[Vec<String>]) -> Option<String> {
    let with_notes = images.iter().filter(|notes| !notes.is_empty()).count();
    if with_notes == 0 {
        return None;
    }
    let mut text = String::new();
    for (index, notes) in images.iter().enumerate() {
        if notes.is_empty() {
            continue;
        }
        text.push_str("\n\n");
        if with_notes > 1 {
            text.push_str(&format!("Image {}:\n", index + 1));
        }
        let lines: Vec<String> = notes
            .iter()
            .enumerate()
            .map(|(number, note)| format!("{}: {note}", number + 1))
            .collect();
        text.push_str(&lines.join("\n"));
    }
    Some(text)
}

/// An image marked up in a composer: the original, and the marks a copy has drawn in.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct MarkedImage {
    pub original: AttachmentId,
    pub marks: Vec<Mark>,
}

/// Marked-up copies by what they're copies of, so a chip whose copy is opened again (after
/// leaving the thread too) shows the original under the marks, to change or revert, while the
/// app runs.
#[derive(Default)]
struct MarkedImages(HashMap<AttachmentImage, MarkedImage>);

impl Global for MarkedImages {}

/// What `image` is a marked-up copy of, if it's one.
pub(crate) fn marked_image(image: &AttachmentImage, cx: &App) -> Option<MarkedImage> {
    cx.try_global::<MarkedImages>()?.0.get(image).cloned()
}

pub(crate) fn remember_marked_image(copy: AttachmentImage, marked: MarkedImage, cx: &mut App) {
    cx.default_global::<MarkedImages>().0.insert(copy, marked);
}

/// What the viewer emits when markup ends: the marks Done kept, or Revert to Original.
pub(crate) enum MarkupEvent {
    Done(Vec<Mark>),
    Revert,
}

/// A press on the image while marking up, until it's released.
enum Gesture {
    /// Drawing the last mark.
    Drawing { before: Vec<Mark> },
    /// Moving a mark, from where the mouse last was. One that isn't moved was clicked.
    Moving {
        index: usize,
        last: Point<f32>,
        before: Vec<Mark>,
        moved: bool,
    },
}

/// A label or note being typed, in a field over the image.
struct Typing {
    index: usize,
    input: Entity<TextInput>,
    /// The marks before it, which Escape goes back to.
    before: Vec<Mark>,
    _changes: Subscription,
}

/// The marks on an image the viewer was opened on from the composer, and marking it up.
pub(crate) struct Markup {
    /// The marks as Done last kept them, which Cancel goes back to.
    kept: Vec<Mark>,
    marks: Vec<Mark>,
    /// Whether the toolbar is up, so a press on the image draws.
    editing: bool,
    tool: MarkupTool,
    color: MarkupColor,
    undo: Vec<Vec<Mark>>,
    redo: Vec<Vec<Mark>>,
    gesture: Option<Gesture>,
    typing: Option<Typing>,
}

#[cfg(test)]
mod tests;
