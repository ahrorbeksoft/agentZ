//! Height that animates as what's inside opens or closes, as t3code's `AnimatedHeight` does:
//! the content takes its new size at once, and the element around it goes from its old height
//! to the new one over [`HEIGHT_DURATION`], easing out and clipped while it moves, so what's
//! below slides instead of jumping. GPUI lays out without transitions, so the element keeps the
//! content's height from the frame before and draws the next frame until it's there. Under
//! Reduce Motion it snaps.
//!
//! In a list, a row keeps the height it was last measured at while it's out of view, so a row
//! that leaves the view mid-motion is to be measured again once it's done
//! (`ListState::remeasure_items`).

use std::time::Duration;
use web_time::Instant;

use gpui::{
    AnyElement, App, Bounds, ContentMask, Element, ElementId, GlobalElementId, InspectorElementId,
    IntoElement, LayoutId, Pixels, Style, Window, point, px, size,
};

/// How long a height takes to reach its new value (t3code's `duration-200`).
pub(crate) const HEIGHT_DURATION: Duration = Duration::from_millis(200);

/// How far past its sides and top the content may draw while clipped, so a card's border just
/// outside its row isn't cut (t3code's `overflow-clip-margin: 2px`).
const CLIP_MARGIN: Pixels = px(2.);

/// What the height follows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Motion {
    /// Whether the content is open: each change from what was last drawn goes from the height
    /// then to the new one. Closed, the element is as tall as nothing.
    Toggle(bool),
    /// Whether the content is open, a change taking its new height at once: for what changed
    /// where nobody saw it (out of view, where a list only measures it).
    Held(bool),
    /// Content that came with something opening: it grows from nothing, from `Instant`.
    Appear(Instant),
    /// Content that goes with something closing: it shrinks to nothing, from `Instant`.
    Leave(Instant),
}

/// Wraps `child` in an element whose height follows `motion`. Its id keeps its state between
/// frames, so it must be the same each frame and unique among its siblings.
pub(crate) fn animated_height(
    id: impl Into<ElementId>,
    motion: Motion,
    child: impl IntoElement,
) -> AnimatedHeight {
    AnimatedHeight {
        id: id.into(),
        motion,
        closed_height: px(0.),
        child: child.into_any_element(),
    }
}

pub(crate) struct AnimatedHeight {
    id: ElementId,
    motion: Motion,
    /// How tall it is while [`Motion::Toggle`] or [`Motion::Held`] has it closed.
    closed_height: Pixels,
    child: AnyElement,
}

/// What an element remembers between frames.
#[derive(Default)]
struct HeightState {
    /// `Motion::Toggle`'s value when last drawn.
    open: Option<bool>,
    /// The content's own height, as last drawn.
    natural: Option<Pixels>,
    /// A toggle's motion: the height it started from, and when.
    toggled: Option<(Pixels, Instant)>,
}

impl HeightState {
    /// Where a toggle's motion is, from 0 to 1, or None once it's over.
    fn toggle_progress(&self, now: Instant) -> Option<f32> {
        let (_, started) = self.toggled?;
        let progress = progress(started, now);
        (progress < 1.).then_some(progress)
    }

    /// The toggled element's height at `now`: None when it's the content's own.
    fn toggle_height(&self, now: Instant, closed_height: Pixels) -> Option<Pixels> {
        let open = self.open.unwrap_or(true);
        let target = if open {
            self.natural.unwrap_or_default()
        } else {
            closed_height
        };
        match (self.toggled, self.toggle_progress(now)) {
            (Some((from, _)), Some(progress)) => Some(from + (target - from) * ease_out(progress)),
            _ if open => None,
            _ => Some(closed_height),
        }
    }
}

/// How far a motion from `started` is at `now`, from 0 to 1.
fn progress(started: Instant, now: Instant) -> f32 {
    (now.saturating_duration_since(started).as_secs_f32() / HEIGHT_DURATION.as_secs_f32()).min(1.)
}

/// CSS's ease-out, as a cubic (as the sidebar's sliding rows ease).
fn ease_out(progress: f32) -> f32 {
    1. - (1. - progress).powi(3)
}

pub(crate) struct HeightLayout {
    child: LayoutId,
    /// Whether the height is fixed below the content's, so it's clipped.
    clips: bool,
}

impl AnimatedHeight {
    /// Shows that much of the content while it's closed, rather than nothing.
    pub(crate) fn closed_height(mut self, height: Pixels) -> Self {
        self.closed_height = height;
        self
    }

    /// The height to lay out at `now` (None for the content's own), and whether it's still
    /// moving.
    fn height(&self, state: &mut HeightState, now: Instant, cx: &App) -> (Option<Pixels>, bool) {
        let reduce_motion = cx.reduce_motion();
        match self.motion {
            Motion::Held(open) => {
                state.open = Some(open);
                state.toggled = None;
                (state.toggle_height(now, self.closed_height), false)
            }
            Motion::Toggle(open) => {
                if state.open != Some(open) {
                    // A first draw has nothing to move from.
                    let from = state
                        .open
                        .is_some()
                        .then(|| {
                            state
                                .toggle_height(now, self.closed_height)
                                .unwrap_or(state.natural.unwrap_or_default())
                        })
                        .filter(|_| !reduce_motion);
                    state.toggled = from.map(|from| (from, now));
                    state.open = Some(open);
                }
                if reduce_motion {
                    state.toggled = None;
                }
                let moving = state.toggle_progress(now).is_some();
                (state.toggle_height(now, self.closed_height), moving)
            }
            Motion::Appear(started) => {
                let progress = progress(started, now);
                if reduce_motion || progress >= 1. {
                    return (None, false);
                }
                // Not drawn yet, it starts from nothing.
                let height = state.natural.unwrap_or_default() * ease_out(progress);
                (Some(height), true)
            }
            Motion::Leave(started) => {
                let progress = progress(started, now);
                if reduce_motion || progress >= 1. {
                    return (Some(px(0.)), false);
                }
                // Drawn for the first time as it leaves, it starts at its own height.
                let height = state
                    .natural
                    .map(|natural| natural * (1. - ease_out(progress)));
                (height, true)
            }
        }
    }
}

impl Element for AnimatedHeight {
    type RequestLayoutState = HeightLayout;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static core::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        let now = cx.background_executor().now();
        let (height, moving) = match id {
            Some(id) => window.with_element_state(id, |state: Option<HeightState>, _| {
                let mut state = state.unwrap_or_default();
                let result = self.height(&mut state, now, cx);
                (result, state)
            }),
            None => (None, false),
        };
        if moving {
            window.request_animation_frame();
        }
        let child = self.child.request_layout(window, cx);
        let mut style = Style::default();
        // In a column, the height it's given holds: the content's doesn't raise it.
        style.flex_shrink = 0.;
        style.min_size.height = px(0.).into();
        if let Some(height) = height {
            style.size.height = height.into();
        }
        let layout_id = window.request_layout(style, [child], cx);
        (
            layout_id,
            HeightLayout {
                child,
                clips: height.is_some(),
            },
        )
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) {
        let natural = window.layout_bounds(layout.child).size.height;
        if let Some(id) = id {
            window.with_element_state(id, |state: Option<HeightState>, _| {
                let mut state = state.unwrap_or_default();
                state.natural = Some(natural);
                ((), state)
            });
        }
        if layout.clips {
            window.with_content_mask(Some(clip_mask(bounds)), |window| {
                self.child.prepaint(window, cx)
            });
        } else {
            self.child.prepaint(window, cx);
        }
    }

    fn paint(
        &mut self,
        _id: Option<&GlobalElementId>,
        _inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        layout: &mut Self::RequestLayoutState,
        _prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        if layout.clips {
            window.with_content_mask(Some(clip_mask(bounds)), |window| {
                self.child.paint(window, cx)
            });
        } else {
            self.child.paint(window, cx);
        }
    }
}

/// The element's bounds with room for a border just outside its sides and top.
fn clip_mask(bounds: Bounds<Pixels>) -> ContentMask<Pixels> {
    ContentMask {
        bounds: Bounds::new(
            point(bounds.origin.x - CLIP_MARGIN, bounds.origin.y - CLIP_MARGIN),
            size(
                bounds.size.width + CLIP_MARGIN * 2.,
                bounds.size.height + CLIP_MARGIN,
            ),
        ),
    }
}

#[cfg(test)]
mod tests;
