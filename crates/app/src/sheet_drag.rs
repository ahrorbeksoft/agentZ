//! Dragging a phone's sheet down to put it away (`design/phone`): from its grabber and title,
//! or from anywhere in it while its content is at its top. The sheet follows the finger, and
//! closes once it has gone far enough or is flung.

use std::time::Duration;

use gpui::{
    Animation, AnimationExt as _, AnyElement, App, Axis, Context, DispatchPhase, IntoElement,
    ParentElement as _, Pixels, ScrollEvent, Styled as _, TouchPhase, Window, div, ease_out_quint,
    px,
};

use ui::prelude::FluentBuilder as _;

use crate::touch_pan::{PanStep, TouchPan, touch_pan_layer};

/// How far down a sheet's top a drag starts whatever its content is scrolled to: the grabber
/// and the title.
const HANDLE_HEIGHT: Pixels = px(56.);
/// Dragged this far it closes when let go.
const CLOSE_TRAVEL: Pixels = px(110.);
/// Or let go while it moves this many pixels a second.
const CLOSE_FLING: Pixels = px(540.);
/// How far under its place a sheet starts as it opens.
const RISE: Pixels = px(56.);
const RISE_DURATION: Duration = Duration::from_millis(180);

#[derive(Default)]
pub struct SheetDrag {
    pan: TouchPan,
    can_drag: bool,
    claimed: bool,
    offset: Pixels,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SheetStep {
    /// The finger isn't dragging the sheet: the event is its content's.
    Ignored,
    Dragged,
    Closed,
}

impl SheetDrag {
    /// How far down the finger has the sheet.
    pub fn offset(&self) -> Pixels {
        self.offset
    }

    /// `top` is where the sheet starts in the window, and `is_at_top` whether its content has
    /// nothing above to scroll back to.
    fn step(&mut self, event: &ScrollEvent, top: Pixels, is_at_top: bool) -> SheetStep {
        let is_start = event.touch_phase == TouchPhase::Started;
        let Some(step) = self.pan.step(event) else {
            return SheetStep::Ignored;
        };
        if is_start {
            self.can_drag = is_at_top || self.pan.start().y < top + HANDLE_HEIGHT;
            self.claimed = false;
            self.offset = px(0.);
        }
        match step {
            PanStep::Moved => {
                self.claimed |= self.can_drag
                    && self.pan.axis() == Some(Axis::Vertical)
                    && self.pan.travel().y > px(0.);
                // Up first, it scrolls the content, which a turn down then scrolls back.
                self.can_drag &= self.claimed || self.pan.axis().is_none();
                if !self.claimed {
                    return SheetStep::Ignored;
                }
                self.offset = self.pan.travel().y.max(px(0.));
                SheetStep::Dragged
            }
            PanStep::Released { flung } => {
                if !std::mem::take(&mut self.claimed) {
                    return SheetStep::Ignored;
                }
                let offset = std::mem::take(&mut self.offset);
                if offset > CLOSE_TRAVEL || offset > px(0.) && flung.y > CLOSE_FLING {
                    SheetStep::Closed
                } else {
                    SheetStep::Dragged
                }
            }
        }
    }
}

/// One touch event over the sheet of `owner`, which `close` puts away. A drag's events stop
/// here, so they don't also scroll what's in the sheet.
pub fn drag<T: 'static>(
    owner: &mut T,
    sheet: fn(&mut T) -> &mut SheetDrag,
    close: impl FnOnce(&mut T, &mut Window, &mut Context<T>),
    top: Pixels,
    is_at_top: bool,
    event: &ScrollEvent,
    window: &mut Window,
    cx: &mut Context<T>,
) {
    let step = sheet(owner).step(event, top, is_at_top);
    if step == SheetStep::Ignored {
        return;
    }
    cx.stop_propagation();
    if step == SheetStep::Closed {
        close(owner, window, cx);
    }
    cx.notify();
}

/// The sheet, risen into place as it opens and moved down by the drag, with the layer that
/// hears it; `fills_height` for one as high as it can be. `id` is of this opening, so another one rises again.
pub fn render_draggable(
    id: impl Into<gpui::ElementId>,
    sheet: impl IntoElement,
    offset: Pixels,
    fills_height: bool,
    on_pan: impl Fn(&ScrollEvent, Pixels, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let top = std::rc::Rc::new(std::cell::Cell::new(px(0.)));
    let moved = div()
        .relative()
        .w_full()
        .when(fills_height, |sheet| sheet.h_full())
        .top(offset)
        .child(sheet)
        .with_animation(
            id,
            Animation::new(RISE_DURATION).with_easing(ease_out_quint()),
            move |sheet, delta| sheet.top(offset + RISE * (1. - delta)),
        );
    // The layer stays where the sheet was: a touch counts as where it started all the way, which
    // a layer that moved down with the sheet would leave.
    div()
        .relative()
        .w_full()
        .when(fills_height, |place| place.h_full())
        .child(moved)
        .child(
            gpui::canvas(
                {
                    let top = top.clone();
                    move |bounds, _, _| top.set(bounds.top())
                },
                |_, _, _, _| {},
            )
            .absolute()
            .inset_0(),
        )
        .child(touch_pan_layer(
            DispatchPhase::Capture,
            move |event, window, cx| on_pan(event, top.get(), window, cx),
        ))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use gpui::{ScrollDelta, ScrollSource, point};

    use super::*;

    fn event(phase: TouchPhase, y: f32, delta: f32) -> ScrollEvent {
        ScrollEvent {
            position: point(px(100.), px(y)),
            delta: ScrollDelta::Pixels(point(px(0.), px(delta))),
            touch_phase: phase,
            source: ScrollSource::Touch,
            modifiers: Default::default(),
        }
    }

    /// The steps of a drag from `y`, by these deltas, over a sheet that starts at 200.
    fn steps(y: f32, is_at_top: bool, deltas: &[f32]) -> Vec<SheetStep> {
        steps_and_pause(y, is_at_top, deltas, false)
    }

    /// The same, the finger resting before it lifts with `pauses`, which is no fling.
    fn steps_and_pause(y: f32, is_at_top: bool, deltas: &[f32], pauses: bool) -> Vec<SheetStep> {
        let mut drag = SheetDrag::default();
        let last = deltas.len() - 1;
        deltas
            .iter()
            .enumerate()
            .map(|(index, delta)| {
                let phase = match index {
                    0 => TouchPhase::Started,
                    _ if index == last => TouchPhase::Ended,
                    _ => TouchPhase::Moved,
                };
                if pauses && index == last {
                    std::thread::sleep(Duration::from_millis(100));
                }
                drag.step(&event(phase, y, *delta), px(200.), is_at_top)
            })
            .collect()
    }

    #[test]
    fn a_drag_down_closes_the_sheet_only_far_enough() {
        use SheetStep::*;
        assert_eq!(
            steps(210., false, &[4., 80., 40., 0.]),
            [Dragged, Dragged, Dragged, Closed]
        );
        assert_eq!(
            steps_and_pause(210., false, &[4., 20., 2., 0.], true).last(),
            Some(&Dragged)
        );
        // Flung, a short way does.
        assert_eq!(steps(210., false, &[4., 20., 0.]).last(), Some(&Closed));
    }

    #[test]
    fn the_content_keeps_the_drags_that_scroll_it() {
        use SheetStep::*;
        // Its content scrolled down, a drag in it scrolls back.
        assert_eq!(steps(500., false, &[4., 200., 0.]), [Ignored; 3]);
        assert_eq!(
            steps(500., true, &[4., 200., 0.]),
            [Dragged, Dragged, Closed]
        );
        // A drag that starts upwards is a scroll to its end.
        assert_eq!(steps(500., true, &[-4., 200., 0.]), [Ignored; 3]);
    }
}
