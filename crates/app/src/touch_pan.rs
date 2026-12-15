//! One finger's pan, followed through GPUI's touch scroll events, and the invisible layers
//! gesture owners listen through.

use std::time::Duration;

use web_time::Instant;

use gpui::{
    App, Axis, Bounds, DispatchPhase, HitboxBehavior, IntoElement, LongPressEvent, Pixels, Point,
    ScrollEvent, ScrollSource, Styled as _, TouchPhase, Window, canvas, point, px,
};

const FLING_WINDOW: Duration = Duration::from_millis(80);

/// One finger's pan, followed through GPUI's touch scroll events.
pub struct TouchPan {
    down: bool,
    start: Point<Pixels>,
    travel: Point<Pixels>,
    axis: Option<Axis>,
    last_step: Point<Pixels>,
    last_step_at: Option<Instant>,
}

impl Default for TouchPan {
    fn default() -> Self {
        Self {
            down: false,
            start: point(px(0.), px(0.)),
            travel: point(px(0.), px(0.)),
            axis: None,
            last_step: point(px(0.), px(0.)),
            last_step_at: None,
        }
    }
}

pub enum PanStep {
    Moved,
    Released { flung: Point<Pixels> },
}

impl TouchPan {
    /// None for anything that isn't a finger's pan: wheel/trackpad scrolls and touch momentum.
    pub fn step(&mut self, event: &ScrollEvent) -> Option<PanStep> {
        if event.source != ScrollSource::Touch {
            return None;
        }
        let delta = event.delta.pixel_delta(px(1.));
        match event.touch_phase {
            TouchPhase::Started => {
                self.down = true;
                self.start = event.position;
                self.travel = point(px(0.), px(0.));
                self.axis = None;
                self.add_travel(delta);
                self.note_step(delta);
                Some(PanStep::Moved)
            }
            TouchPhase::Moved if self.down => {
                self.add_travel(delta);
                self.note_step(delta);
                Some(PanStep::Moved)
            }
            TouchPhase::Ended if self.down => {
                self.add_travel(delta);
                self.down = false;
                let flung = if self
                    .last_step_at
                    .is_some_and(|at| at.elapsed() <= FLING_WINDOW)
                {
                    self.last_step
                } else {
                    point(px(0.), px(0.))
                };
                Some(PanStep::Released { flung })
            }
            TouchPhase::Cancelled if self.down => {
                self.down = false;
                Some(PanStep::Released {
                    flung: point(px(0.), px(0.)),
                })
            }
            _ => None,
        }
    }

    fn add_travel(&mut self, delta: Point<Pixels>) {
        self.travel += delta;
        if self.axis.is_none() {
            if self.travel.x.abs() > px(0.) && self.travel.x.abs() >= self.travel.y.abs() {
                self.axis = Some(Axis::Horizontal);
            } else if self.travel.y.abs() > px(0.) {
                self.axis = Some(Axis::Vertical);
            }
        }
    }

    /// The fling is the last move before the release, not the release's own small remaining delta.
    fn note_step(&mut self, delta: Point<Pixels>) {
        self.last_step = delta;
        self.last_step_at = Some(Instant::now());
    }

    pub fn start(&self) -> Point<Pixels> {
        self.start
    }

    pub fn travel(&self) -> Point<Pixels> {
        self.travel
    }

    pub fn axis(&self) -> Option<Axis> {
        self.axis
    }
}

/// An invisible layer filling its (relative) parent that hears touch pans starting inside it,
/// in the given dispatch phase.
pub fn touch_pan_layer(
    phase: DispatchPhase,
    on_pan: impl Fn(&ScrollEvent, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    canvas(
        |bounds, window, _| window.insert_hitbox(bounds, HitboxBehavior::Normal),
        move |_, hitbox, window, _| {
            window.on_mouse_event(move |event: &ScrollEvent, event_phase, window, cx| {
                if event_phase == phase
                    && event.source == ScrollSource::Touch
                    && hitbox.is_hovered(window)
                {
                    on_pan(event, window, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// The same for long presses; the handler also gets the layer's bounds.
pub fn long_press_layer(
    on_long_press: impl Fn(&LongPressEvent, Bounds<Pixels>, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    canvas(
        |bounds, window, _| (bounds, window.insert_hitbox(bounds, HitboxBehavior::Normal)),
        move |bounds, (_, hitbox), window, _| {
            window.on_mouse_event(move |event: &LongPressEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble && hitbox.is_hovered(window) {
                    on_long_press(event, bounds, window, cx);
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{ScrollDelta, TouchPhase};

    fn event(phase: TouchPhase, x: f32, y: f32, source: ScrollSource) -> ScrollEvent {
        ScrollEvent {
            position: point(px(10.), px(20.)),
            delta: ScrollDelta::Pixels(point(px(x), px(y))),
            touch_phase: phase,
            source,
            modifiers: Default::default(),
        }
    }

    #[test]
    fn finger_pan_sums_travel_and_reports_release() {
        let mut pan = TouchPan::default();
        assert!(matches!(
            pan.step(&event(TouchPhase::Started, 2., 0., ScrollSource::Touch)),
            Some(PanStep::Moved)
        ));
        assert!(matches!(
            pan.step(&event(TouchPhase::Moved, 8., 0., ScrollSource::Touch)),
            Some(PanStep::Moved)
        ));
        assert_eq!(pan.travel().x, px(10.));
        assert_eq!(pan.axis(), Some(Axis::Horizontal));
        let Some(PanStep::Released { flung }) =
            pan.step(&event(TouchPhase::Ended, 1., 0., ScrollSource::Touch))
        else {
            panic!("finger release reports its release");
        };
        assert_eq!(pan.travel().x, px(11.));
        assert_eq!(flung.x, px(8.));
    }

    #[test]
    fn momentum_after_release_is_ignored() {
        let mut pan = TouchPan::default();
        pan.step(&event(TouchPhase::Started, 4., 0., ScrollSource::Touch));
        pan.step(&event(TouchPhase::Ended, 0., 0., ScrollSource::Touch));
        assert!(
            pan.step(&event(TouchPhase::Moved, 10., 0., ScrollSource::Touch))
                .is_none()
        );
        assert!(
            pan.step(&event(TouchPhase::Ended, 1., 0., ScrollSource::Touch))
                .is_none()
        );
        assert_eq!(pan.travel().x, px(4.));
    }

    #[test]
    fn pointer_scroll_is_ignored() {
        let mut pan = TouchPan::default();
        assert!(
            pan.step(&event(TouchPhase::Started, 4., 0., ScrollSource::Pointer))
                .is_none()
        );
        assert!(
            pan.step(&event(TouchPhase::Moved, 4., 0., ScrollSource::Pointer))
                .is_none()
        );
    }
}
