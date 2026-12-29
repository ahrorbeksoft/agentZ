//! Mouse wheel smoothing. A trackpad sends many small pixel deltas, which is already smooth;
//! a mouse wheel notch arrives as one 100-120 px or 3-line jump, where the browser's own pages
//! animate it. Notched deltas are spread over a few frames here so a mouse wheel scrolls as
//! smoothly in the app as in the browser's own pages.

#[cfg(target_family = "wasm")]
use gpui::{PlatformInput, ScrollDelta, ScrollEvent, ScrollSource, TouchPhase, point, px};
#[cfg(target_family = "wasm")]
use wasm_bindgen::JsCast;
#[cfg(target_family = "wasm")]
use wasm_bindgen::JsValue;

#[cfg(target_family = "wasm")]
use crate::events::{EventListenerHandle, modifiers_from_wheel_event, mouse_position_in_element};
#[cfg(target_family = "wasm")]
use crate::window::WebWindowInner;
#[cfg(target_family = "wasm")]
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum WheelUnit {
    Pixels,
    Lines,
}

pub(crate) struct WheelSample {
    pub delta: (f32, f32),
    pub delta_mode: u32,
    /// `wheelDeltaX/Y`, 0 when absent.
    pub legacy_delta: (f32, f32),
    /// ctrl or meta held.
    pub zooming: bool,
}

/// Whether the event is one notch of a mouse wheel rather than a trackpad's or the system's
/// own smooth stream.
pub(crate) fn is_notched(sample: &WheelSample, host_is_mac: bool) -> bool {
    // macOS accelerates mouse wheels itself and its browsers don't animate them.
    if host_is_mac || sample.zooming {
        return false;
    }
    if sample.delta_mode == 1 || sample.delta_mode == 2 {
        return true;
    }
    if sample.delta_mode == 0 {
        // Chrome and Safari report one notch as ~100-120 device pixels with a legacy
        // wheelDelta of 120 per notch; a trackpad's stream is small and fractional.
        let dominant_x = sample.delta.0.abs() >= sample.delta.1.abs();
        let (delta, legacy) = if dominant_x {
            (sample.delta.0, sample.legacy_delta.0)
        } else {
            (sample.delta.1, sample.legacy_delta.1)
        };
        return legacy != 0.0 && legacy % 120.0 == 0.0 && delta.abs() >= 40.0;
    }
    false
}

pub(crate) struct WheelAnimation {
    remaining: (f32, f32),
    unit: WheelUnit,
}

impl WheelAnimation {
    pub(crate) fn new() -> Self {
        Self {
            remaining: (0.0, 0.0),
            unit: WheelUnit::Pixels,
        }
    }

    /// Adds a notch's delta. When the unit changes, what was left is returned so the caller
    /// can dispatch it at once first.
    pub(crate) fn push(
        &mut self,
        delta: (f32, f32),
        unit: WheelUnit,
    ) -> Option<((f32, f32), WheelUnit)> {
        let flush = if unit != self.unit && self.is_active() {
            let flushed = (self.remaining, self.unit);
            self.remaining = (0.0, 0.0);
            Some(flushed)
        } else {
            None
        };
        self.unit = unit;
        let mut remaining = [self.remaining.0, self.remaining.1];
        for axis in 0..2 {
            let new = [delta.0, delta.1][axis];
            remaining[axis] =
                if remaining[axis] != 0.0 && new != 0.0 && remaining[axis].signum() != new.signum()
                {
                    new
                } else {
                    remaining[axis] + new
                };
        }
        self.remaining = (remaining[0], remaining[1]);
        flush
    }

    /// Moves the animation forward by `elapsed_ms` and returns what to scroll now, or `None`
    /// when idle.
    pub(crate) fn step(&mut self, elapsed_ms: f32) -> Option<((f32, f32), WheelUnit)> {
        if !self.is_active() {
            return None;
        }
        let elapsed = elapsed_ms.clamp(1.0, 34.0);
        let fraction = 1.0 - (-elapsed / 45.0).exp();
        let (minimum, finish_below) = match self.unit {
            WheelUnit::Pixels => (1.0, 0.5),
            WheelUnit::Lines => (0.03, 0.015),
        };
        let mut out = [0.0, 0.0];
        let mut remaining = [self.remaining.0, self.remaining.1];
        for axis in 0..2 {
            let axis_remaining = remaining[axis];
            if axis_remaining == 0.0 {
                continue;
            }
            if axis_remaining.abs() < finish_below {
                out[axis] = axis_remaining;
                remaining[axis] = 0.0;
                continue;
            }
            let moved = axis_remaining * fraction;
            let magnitude = moved.abs().max(minimum).min(axis_remaining.abs());
            let moved = magnitude.copysign(axis_remaining);
            out[axis] = moved;
            remaining[axis] = axis_remaining - moved;
        }
        self.remaining = (remaining[0], remaining[1]);
        let out = (out[0], out[1]);
        if out.0 == 0.0 && out.1 == 0.0 {
            None
        } else {
            Some((out, self.unit))
        }
    }

    /// Returns whatever is left unscrolled and leaves the animation idle.
    pub(crate) fn flush(&mut self) -> Option<((f32, f32), WheelUnit)> {
        if !self.is_active() {
            return None;
        }
        let flushed = (self.remaining, self.unit);
        self.remaining = (0.0, 0.0);
        Some(flushed)
    }

    pub(crate) fn is_active(&self) -> bool {
        self.remaining.0 != 0.0 || self.remaining.1 != 0.0
    }
}

#[cfg(target_family = "wasm")]
impl WebWindowInner {
    pub(crate) fn register_wheel(self: &Rc<Self>) -> EventListenerHandle {
        let this = Rc::clone(self);
        self.listen_non_passive("wheel", move |event: JsValue| {
            let event: web_sys::WheelEvent = event.unchecked_into();
            event.prevent_default();

            let mouse_event: &web_sys::MouseEvent = event.as_ref();
            let position = mouse_position_in_element(mouse_event);
            let modifiers = modifiers_from_wheel_event(mouse_event, this.is_mac);

            {
                let mut current_state = this.state.borrow_mut();
                current_state.modifiers = modifiers;
            }

            let sample = WheelSample {
                delta: (-event.delta_x() as f32, -event.delta_y() as f32),
                delta_mode: event.delta_mode(),
                legacy_delta: (
                    legacy_wheel_delta(&event, "wheelDeltaX"),
                    legacy_wheel_delta(&event, "wheelDeltaY"),
                ),
                zooming: modifiers.control || modifiers.platform,
            };

            if is_notched(&sample, this.is_mac) {
                let viewport_height = this.state.borrow().bounds.size.height;
                // Page mode is converted to pixels before the animation ever sees it.
                let (delta, unit) = match sample.delta_mode {
                    1 => (sample.delta, WheelUnit::Lines),
                    2 => (
                        (
                            sample.delta.0 * f32::from(viewport_height) * 0.875,
                            sample.delta.1 * f32::from(viewport_height) * 0.875,
                        ),
                        WheelUnit::Pixels,
                    ),
                    _ => (sample.delta, WheelUnit::Pixels),
                };
                if this.reduce_motion.get() {
                    let flush = this.wheel_animation.borrow_mut().flush();
                    if let Some(((x, y), unit)) = flush {
                        this.dispatch_scroll(position, modifiers, x, y, unit);
                    }
                    this.dispatch_scroll(position, modifiers, delta.0, delta.1, unit);
                    return;
                }
                let was_idle = !this.wheel_animation.borrow().is_active();
                let flush = this.wheel_animation.borrow_mut().push(delta, unit);
                if let Some(((x, y), unit)) = flush {
                    this.dispatch_scroll(position, modifiers, x, y, unit);
                }
                this.wheel_target.set((position, modifiers));
                if was_idle {
                    let now = this
                        .browser_window
                        .performance()
                        .map(|performance| performance.now())
                        .unwrap_or(0.0);
                    this.wheel_last_step_ms.set(now - 16.7);
                }
                this.wake_frame_loop();
            } else {
                let flush = this.wheel_animation.borrow_mut().flush();
                if let Some(((x, y), unit)) = flush {
                    this.dispatch_scroll(position, modifiers, x, y, unit);
                }
                match sample.delta_mode {
                    1 => this.dispatch_scroll(
                        position,
                        modifiers,
                        sample.delta.0,
                        sample.delta.1,
                        WheelUnit::Lines,
                    ),
                    _ => this.dispatch_scroll(
                        position,
                        modifiers,
                        sample.delta.0,
                        sample.delta.1,
                        WheelUnit::Pixels,
                    ),
                }
            }
        })
    }

    pub(crate) fn dispatch_scroll(
        &self,
        position: gpui::Point<gpui::Pixels>,
        modifiers: gpui::Modifiers,
        x: f32,
        y: f32,
        unit: WheelUnit,
    ) {
        let delta = match unit {
            WheelUnit::Lines => ScrollDelta::Lines(point(x, y)),
            WheelUnit::Pixels => ScrollDelta::Pixels(point(px(x), px(y))),
        };
        self.dispatch_input(PlatformInput::Scroll(ScrollEvent {
            position,
            delta,
            modifiers,
            touch_phase: TouchPhase::Moved,
            source: ScrollSource::Pointer,
        }));
    }

    /// Steps the wheel animation at the top of each animation frame, dispatching the slice of
    /// the notch that belongs to this frame.
    pub(crate) fn step_wheel_animation(&self) {
        if !self.wheel_animation.borrow().is_active() {
            return;
        }
        let now = self
            .browser_window
            .performance()
            .map(|performance| performance.now())
            .unwrap_or(0.0);
        let last = self.wheel_last_step_ms.replace(now);
        let step = self.wheel_animation.borrow_mut().step((now - last) as f32);
        if let Some(((x, y), unit)) = step {
            let (position, modifiers) = self.wheel_target.get();
            self.dispatch_scroll(position, modifiers, x, y, unit);
        }
        if self.wheel_animation.borrow().is_active() {
            self.wake_frame_loop();
        }
    }
}

#[cfg(target_family = "wasm")]
fn legacy_wheel_delta(event: &web_sys::WheelEvent, key: &str) -> f32 {
    js_sys::Reflect::get(event.as_ref(), &key.into())
        .ok()
        .and_then(|value| value.as_f64())
        .unwrap_or(0.0) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(
        delta: (f32, f32),
        delta_mode: u32,
        legacy: (f32, f32),
        zooming: bool,
    ) -> WheelSample {
        WheelSample {
            delta,
            delta_mode,
            legacy_delta: legacy,
            zooming,
        }
    }

    #[test]
    fn is_notched_classifies_wheel_events() {
        // Chrome's notch: 100 pixels, legacy 120.
        assert!(is_notched(
            &sample((0.0, 100.0), 0, (0.0, 120.0), false),
            false
        ));
        // A smaller Linux notch still counts.
        assert!(is_notched(
            &sample((0.0, 53.0), 0, (0.0, 120.0), false),
            false
        ));
        // A trackpad's small fractional stream does not.
        assert!(!is_notched(
            &sample((0.0, 3.5), 0, (0.0, 10.5), false),
            false
        ));
        // Firefox's lines are always notches.
        assert!(is_notched(&sample((0.0, 3.0), 1, (0.0, 0.0), false), false));
        // Never on a Mac host.
        assert!(!is_notched(
            &sample((0.0, 100.0), 0, (0.0, 120.0), false),
            true
        ));
        // Never while zooming.
        assert!(!is_notched(
            &sample((0.0, 100.0), 0, (0.0, 120.0), true),
            false
        ));
    }

    #[test]
    fn a_notch_is_spread_over_frames_and_exact() {
        let mut animation = WheelAnimation::new();
        animation.push((0.0, 100.0), WheelUnit::Pixels);
        let mut total = 0.0;
        let mut previous = f32::INFINITY;
        let mut steps = 0;
        while let Some(((x, y), _)) = animation.step(16.7) {
            assert_eq!(x, 0.0);
            assert!(y > 0.0);
            total += y;
            if steps == 0 {
                assert!(
                    y < 50.0,
                    "the first step {y} should be well under the notch"
                );
            } else {
                assert!(y <= previous + 0.001, "steps should not grow");
            }
            previous = y;
            steps += 1;
            assert!(steps < 100);
        }
        assert!((total - 100.0).abs() <= 0.01, "steps summed to {total}");
        assert!(steps <= 20, "took {steps} steps");
        assert!(!animation.is_active());
    }

    #[test]
    fn back_to_back_notches_sum() {
        let mut animation = WheelAnimation::new();
        animation.push((0.0, 100.0), WheelUnit::Pixels);
        assert!(animation.push((0.0, 100.0), WheelUnit::Pixels).is_none());
        let mut total = 0.0;
        while let Some(((_, y), _)) = animation.step(16.7) {
            total += y;
        }
        assert!((total - 200.0).abs() <= 0.01, "steps summed to {total}");
    }

    #[test]
    fn a_reversal_replaces_the_remainder() {
        let mut animation = WheelAnimation::new();
        animation.push((0.0, 100.0), WheelUnit::Pixels);
        animation.step(16.7);
        animation.push((0.0, -100.0), WheelUnit::Pixels);
        let mut total = 0.0;
        while let Some(((_, y), _)) = animation.step(16.7) {
            total += y;
        }
        assert!(
            (total + 100.0).abs() <= 0.01,
            "the reversed notch summed to {total}"
        );
    }

    #[test]
    fn lines_step_and_finish() {
        let mut animation = WheelAnimation::new();
        animation.push((0.0, 3.0), WheelUnit::Lines);
        let mut total = 0.0;
        while let Some(((_, y), unit)) = animation.step(16.7) {
            assert_eq!(unit, WheelUnit::Lines);
            total += y;
        }
        assert!((total - 3.0).abs() <= 0.01, "line steps summed to {total}");
    }

    #[test]
    fn flush_returns_the_exact_remainder() {
        let mut animation = WheelAnimation::new();
        animation.push((0.0, 100.0), WheelUnit::Pixels);
        animation.step(16.7);
        let flushed = animation.flush().expect("active");
        assert!(flushed.0.1 > 0.0 && flushed.0.1 < 100.0);
        let mut total = flushed.0.1;
        while let Some(((_, y), _)) = animation.step(16.7) {
            total += y;
        }
        assert!(!animation.is_active());
        assert!((total - flushed.0.1).abs() < 0.001);
    }
}
