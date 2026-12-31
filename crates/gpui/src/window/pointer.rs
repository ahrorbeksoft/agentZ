use crate::{Pixels, Point};

/// Where the pointer is, as far as the window knows.
///
/// The OS stops reporting positions once the pointer leaves, so the last one
/// must not be hit-tested until the pointer returns.
#[derive(Clone, Copy, Debug)]
pub(super) enum Pointer {
    Inside(Point<Pixels>),
    Outside { last_position: Point<Pixels> },
}

impl Pointer {
    /// The position to hit-test, if the pointer is in the window.
    pub(super) fn position(self) -> Option<Point<Pixels>> {
        match self {
            Self::Inside(position) => Some(position),
            Self::Outside { last_position: _ } => None,
        }
    }

    /// The current position, or the last known one if the pointer left.
    pub(super) fn last_position(self) -> Point<Pixels> {
        match self {
            Self::Inside(position) => position,
            Self::Outside { last_position } => last_position,
        }
    }

    pub(super) fn move_to(&mut self, position: Point<Pixels>) {
        *self = Self::Inside(position);
    }

    /// Returns whether the pointer was in the window.
    pub(super) fn leave(&mut self) -> bool {
        match *self {
            Self::Inside(last_position) => {
                *self = Self::Outside { last_position };
                true
            }
            Self::Outside { last_position: _ } => false,
        }
    }

    /// Updates the position after the window moved under the pointer. That
    /// alone doesn't bring the pointer into the window.
    pub(super) fn sync_position(&mut self, current: Point<Pixels>) {
        match self {
            Self::Inside(position)
            | Self::Outside {
                last_position: position,
            } => *position = current,
        }
    }
}
