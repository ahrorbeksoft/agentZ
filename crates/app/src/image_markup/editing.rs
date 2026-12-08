//! Marking up: starting and ending it, the tool and color, undo and redo, presses and drags on
//! the image, and typing a label or note.

use gpui::{App, Focusable as _, Point, Window, point};
use text_input::{TextInput, TextInputEvent};
use ui::prelude::*;

use super::{
    Gesture, Mark, Markup, MarkupColor, MarkupTool, PICK_DISTANCE, Shape, TEXT_LINE_HEIGHT,
    TEXT_SIZE, Typing, distance,
};
use crate::attachment_image::ImageViewer;

impl Markup {
    pub fn new(marks: Vec<Mark>) -> Self {
        Self {
            kept: marks.clone(),
            marks,
            editing: false,
            tool: MarkupTool::Pen,
            color: MarkupColor::default(),
            undo: Vec::new(),
            redo: Vec::new(),
            gesture: None,
            typing: None,
        }
    }

    #[cfg(test)]
    pub fn marks(&self) -> &[Mark] {
        &self.marks
    }

    pub fn is_editing(&self) -> bool {
        self.editing
    }

    pub fn is_typing(&self) -> bool {
        self.typing.is_some()
    }

    pub fn has_gesture(&self) -> bool {
        self.gesture.is_some()
    }

    /// Whether the image has marks Done kept, which Revert to Original drops.
    pub fn has_kept_marks(&self) -> bool {
        !self.kept.is_empty()
    }

    pub fn start(&mut self) {
        self.editing = true;
        self.undo.clear();
        self.redo.clear();
    }

    /// Ends markup, keeping the marks, and gives them if they changed.
    pub fn finish(&mut self, cx: &App) -> Option<Vec<Mark>> {
        self.finish_typing(cx);
        self.gesture = None;
        self.editing = false;
        if self.marks == self.kept {
            return None;
        }
        self.kept = self.marks.clone();
        Some(self.marks.clone())
    }

    /// Ends markup, dropping the marks made since it started.
    pub fn cancel(&mut self) {
        self.typing = None;
        self.gesture = None;
        self.editing = false;
        self.marks = self.kept.clone();
    }

    pub fn revert(&mut self) {
        self.cancel();
        self.marks.clear();
        self.kept.clear();
    }

    pub fn set_tool(&mut self, tool: MarkupTool, cx: &App) {
        self.finish_typing(cx);
        self.tool = tool;
    }

    /// Picks the color to draw in, which the label or note being typed takes too.
    pub fn set_color(&mut self, color: MarkupColor) {
        self.color = color;
        if let Some(mark) = self
            .typing
            .as_ref()
            .and_then(|typing| self.marks.get_mut(typing.index))
        {
            mark.color = color;
        }
    }

    pub fn undo(&mut self, cx: &App) {
        self.finish_typing(cx);
        if let Some(before) = self.undo.pop() {
            self.redo.push(std::mem::replace(&mut self.marks, before));
        }
    }

    pub fn redo(&mut self, cx: &App) {
        self.finish_typing(cx);
        if let Some(after) = self.redo.pop() {
            self.undo.push(std::mem::replace(&mut self.marks, after));
        }
    }

    /// Keeps `before` to undo to, if the marks changed from it.
    fn checkpoint(&mut self, before: Vec<Mark>) {
        if before != self.marks {
            self.undo.push(before);
            self.redo.clear();
        }
    }

    /// The topmost mark a press at `at` picks, where a point of the screen is `unit` of the
    /// image's pixels.
    fn mark_at(&self, at: Point<f32>, unit: f32) -> Option<usize> {
        self.marks
            .iter()
            .rposition(|mark| mark.distance(at) <= PICK_DISTANCE * unit)
    }

    /// A press at `at` on the image: a mark under it is picked to move, or erased with the
    /// eraser; elsewhere the tool begins a mark. A label or note begun is returned, to type.
    pub fn press(&mut self, at: Point<f32>, unit: f32, cx: &App) -> Option<(usize, Vec<Mark>)> {
        if self.typing.is_some() {
            // A press beside the field being typed in ends it, and does nothing else.
            self.finish_typing(cx);
            return None;
        }
        let before = self.marks.clone();
        if let Some(index) = self.mark_at(at, unit) {
            if self.tool == MarkupTool::Eraser {
                self.marks.remove(index);
                self.checkpoint(before);
            } else {
                self.gesture = Some(Gesture::Moving {
                    index,
                    last: at,
                    before,
                    moved: false,
                });
            }
            return None;
        }
        let shape = match self.tool {
            MarkupTool::Eraser => return None,
            MarkupTool::Pen => Shape::Pen(vec![at]),
            MarkupTool::Rectangle => Shape::Rectangle { from: at, to: at },
            MarkupTool::Arrow => Shape::Arrow { from: at, to: at },
            MarkupTool::Text => Shape::Text {
                at: point(at.x, at.y - TEXT_SIZE * TEXT_LINE_HEIGHT * 0.5 * unit),
                text: String::new(),
            },
            MarkupTool::Note => Shape::Note {
                at,
                text: String::new(),
            },
        };
        let is_typed = matches!(shape, Shape::Text { .. } | Shape::Note { .. });
        self.marks.push(Mark::new(shape, self.color, unit));
        if is_typed {
            return Some((self.marks.len() - 1, before));
        }
        self.gesture = Some(Gesture::Drawing { before });
        None
    }

    /// The mouse moved to `at` while pressed, `unit` of the image's pixels a point.
    pub fn drag(&mut self, at: Point<f32>, unit: f32) {
        match &mut self.gesture {
            Some(Gesture::Drawing { .. }) => {
                let Some(mark) = self.marks.last_mut() else {
                    return;
                };
                match &mut mark.shape {
                    Shape::Pen(points) => {
                        if points.last().is_none_or(|last| distance(*last, at) >= unit) {
                            points.push(at);
                        }
                    }
                    Shape::Rectangle { to, .. } | Shape::Arrow { to, .. } => *to = at,
                    _ => {}
                }
            }
            Some(Gesture::Moving {
                index, last, moved, ..
            }) => {
                let by = point(at.x - last.x, at.y - last.y);
                if !*moved && distance(at, *last) < unit {
                    return;
                }
                *moved = true;
                *last = at;
                if let Some(mark) = self.marks.get_mut(*index) {
                    mark.translate(by);
                }
            }
            None => {}
        }
    }

    /// The press ended. A label or note clicked without moving it is returned, to type in.
    pub fn release(&mut self) -> Option<(usize, Vec<Mark>)> {
        match self.gesture.take()? {
            Gesture::Drawing { before } => {
                if self.marks.last().is_some_and(Mark::is_empty) {
                    self.marks.pop();
                }
                self.checkpoint(before);
                None
            }
            Gesture::Moving {
                index,
                before,
                moved,
                ..
            } => {
                if moved {
                    self.checkpoint(before);
                    return None;
                }
                let is_typed = self.marks.get(index).is_some_and(|mark| {
                    matches!(mark.shape, Shape::Text { .. } | Shape::Note { .. })
                });
                is_typed.then_some((index, before))
            }
        }
    }

    /// Puts a field over a label or note to type it in.
    pub fn start_typing(
        &mut self,
        index: usize,
        before: Vec<Mark>,
        window: &mut Window,
        cx: &mut Context<ImageViewer>,
    ) {
        let Some(mark) = self.marks.get(index) else {
            return;
        };
        let (placeholder, text) = match &mark.shape {
            Shape::Text { text, .. } => ("Label", text.clone()),
            Shape::Note { text, .. } => ("Note", text.clone()),
            _ => return,
        };
        let input = cx.new(|cx| {
            let mut input = TextInput::new(placeholder, cx);
            input.set_text(text, cx);
            input
        });
        window.focus(&input.focus_handle(cx), cx);
        let changes = cx.subscribe(&input, |_, _, _: &TextInputEvent, cx| cx.notify());
        self.typing = Some(Typing {
            index,
            input,
            before,
            _changes: changes,
        });
    }

    /// Keeps what was typed; a label or note left empty goes.
    pub fn finish_typing(&mut self, cx: &App) {
        let Some(typing) = self.typing.take() else {
            return;
        };
        let typed = typing.input.read(cx).text().trim().to_string();
        let Some(mark) = self.marks.get_mut(typing.index) else {
            return;
        };
        if let Some(text) = mark.text_mut() {
            *text = typed;
        }
        if mark.is_empty() {
            self.marks.remove(typing.index);
        }
        self.checkpoint(typing.before);
    }

    /// Drops what was typed, and a label or note begun with it.
    pub fn cancel_typing(&mut self) {
        if let Some(typing) = self.typing.take() {
            self.marks = typing.before;
        }
    }
}
