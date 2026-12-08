use std::time::Duration;

use crate::traits::transformable::Transformable;

/// How often an animation that goes on while something works (a pulse, a shimmer) redraws. Each
/// redraw lays out and paints the whole window (no view is cached, so each one renders again), so
/// redrawing on every frame, 60 times a second, kept the main thread at 35-45% of a core for as
/// long as a turn ran. A pulse or a shimmer still reads as smooth at 15. Spinners need none of
/// this: they turn without a render, or render only when their glyph changes.
pub const LOOPING_ANIMATION_FPS: f32 = 15.;

/// An extension trait for adding common animations to animatable components.
pub trait CommonAnimationExt: Transformable + Sized {
    /// Render this component as rotating, one full turn every `period` seconds.
    ///
    /// The view isn't re-rendered to advance the rotation. All spinners share one phase.
    fn with_rotate_animation(self, period: u64) -> Self {
        self.animate_rotation(Duration::from_secs(period))
    }
}

impl<T: Transformable> CommonAnimationExt for T {}
