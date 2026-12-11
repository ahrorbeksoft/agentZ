//! The push-to-talk key's gesture, independent of where its key events come from.

use crate::app_settings::DictationPushMode;

pub(crate) const PUSH_HOLD_MS: u64 = 300;
const DOUBLE_TAP_MS: u64 = PUSH_HOLD_MS;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PushAction {
    Start,
    Finish,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PushState {
    Idle {
        last_release: Option<u64>,
    },
    FirstTapPressed,
    AwaitingSecondTap {
        released_at: u64,
    },
    SecondTapPressed {
        first_released_at: u64,
    },
    Recording {
        started_at: u64,
        previous_release: Option<u64>,
    },
    Locked,
}

/// Dictator's four push-to-talk modes. Time is milliseconds since any one epoch, so tests
/// don't have to sleep and the event tap can use its own monotonic start.
pub(crate) struct PushGesture {
    mode: DictationPushMode,
    /// Double-tap alone makes no sense for a key that is itself a modifier, as Dictator's
    /// `effective` mode decides; those fall back to hold-or-double-tap.
    double_tap: bool,
    state: PushState,
}

impl PushGesture {
    pub(crate) fn new(mode: DictationPushMode, has_key: bool) -> Self {
        Self {
            mode,
            double_tap: mode == DictationPushMode::DoubleTap && has_key,
            state: PushState::Idle { last_release: None },
        }
    }

    pub(crate) fn down(&mut self, at: u64) -> Option<PushAction> {
        if self.double_tap {
            self.expire(at);
            return match self.state {
                PushState::Idle { .. } => {
                    self.state = PushState::FirstTapPressed;
                    None
                }
                PushState::AwaitingSecondTap { released_at }
                    if at.saturating_sub(released_at) < DOUBLE_TAP_MS =>
                {
                    self.state = PushState::SecondTapPressed {
                        first_released_at: released_at,
                    };
                    None
                }
                PushState::Locked => {
                    self.state = PushState::Idle { last_release: None };
                    Some(PushAction::Finish)
                }
                _ => None,
            };
        }
        match self.state {
            PushState::Idle { last_release } => {
                let previous_release = match self.mode {
                    DictationPushMode::HoldOrDoubleTap => {
                        last_release.filter(|released| at.saturating_sub(*released) < DOUBLE_TAP_MS)
                    }
                    _ => None,
                };
                self.state = PushState::Recording {
                    started_at: at,
                    previous_release,
                };
                Some(PushAction::Start)
            }
            PushState::Locked => {
                self.state = PushState::Idle { last_release: None };
                Some(PushAction::Finish)
            }
            _ => None,
        }
    }

    pub(crate) fn up(&mut self, at: u64) -> Option<PushAction> {
        if self.double_tap {
            return match self.state {
                PushState::FirstTapPressed => {
                    self.state = PushState::AwaitingSecondTap { released_at: at };
                    None
                }
                PushState::SecondTapPressed { first_released_at }
                    if at.saturating_sub(first_released_at) < DOUBLE_TAP_MS =>
                {
                    self.state = PushState::Locked;
                    Some(PushAction::Start)
                }
                PushState::SecondTapPressed { .. } => {
                    self.state = PushState::Idle { last_release: None };
                    None
                }
                PushState::AwaitingSecondTap { released_at }
                    if at.saturating_sub(released_at) >= DOUBLE_TAP_MS =>
                {
                    self.state = PushState::Idle { last_release: None };
                    None
                }
                _ => None,
            };
        }
        match self.state {
            PushState::Recording {
                started_at,
                previous_release,
            } => match self.mode {
                DictationPushMode::Tap => {
                    let _ = started_at;
                    self.state = PushState::Locked;
                    None
                }
                DictationPushMode::HoldOrDoubleTap if previous_release.is_some() => {
                    self.state = PushState::Locked;
                    None
                }
                _ => {
                    self.state = PushState::Idle {
                        last_release: matches!(self.mode, DictationPushMode::HoldOrDoubleTap)
                            .then_some(at),
                    };
                    Some(PushAction::Finish)
                }
            },
            _ => None,
        }
    }

    /// A tap expired before a second tap came.
    pub(crate) fn expire(&mut self, at: u64) {
        if let PushState::AwaitingSecondTap { released_at } = self.state
            && at.saturating_sub(released_at) >= DOUBLE_TAP_MS
        {
            self.state = PushState::Idle { last_release: None };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hold_finishes_when_the_key_comes_up() {
        let mut gesture = PushGesture::new(DictationPushMode::Hold, true);
        assert_eq!(gesture.down(0), Some(PushAction::Start));
        assert_eq!(gesture.up(100), Some(PushAction::Finish));
    }

    #[test]
    fn tap_locks_until_the_next_press() {
        let mut gesture = PushGesture::new(DictationPushMode::Tap, true);
        assert_eq!(gesture.down(0), Some(PushAction::Start));
        assert_eq!(gesture.up(500), None);
        assert_eq!(gesture.down(1000), Some(PushAction::Finish));
        assert_eq!(gesture.up(1100), None);
    }

    #[test]
    fn hold_or_double_tap_locks_the_second_short_press() {
        let mut gesture = PushGesture::new(DictationPushMode::HoldOrDoubleTap, true);
        assert_eq!(gesture.down(0), Some(PushAction::Start));
        assert_eq!(gesture.up(100), Some(PushAction::Finish));
        assert_eq!(gesture.down(250), Some(PushAction::Start));
        assert_eq!(gesture.up(350), None);
        assert_eq!(gesture.down(1000), Some(PushAction::Finish));
        assert_eq!(gesture.up(1100), None);
    }

    #[test]
    fn hold_or_double_tap_still_holds() {
        let mut gesture = PushGesture::new(DictationPushMode::HoldOrDoubleTap, true);
        assert_eq!(gesture.down(0), Some(PushAction::Start));
        assert_eq!(gesture.up(400), Some(PushAction::Finish));
    }

    #[test]
    fn double_tap_starts_after_two_taps() {
        let mut gesture = PushGesture::new(DictationPushMode::DoubleTap, true);
        assert_eq!(gesture.down(0), None);
        assert_eq!(gesture.up(80), None);
        assert_eq!(gesture.down(180), None);
        assert_eq!(gesture.up(260), Some(PushAction::Start));
        assert_eq!(gesture.down(1000), Some(PushAction::Finish));
    }

    #[test]
    fn a_modifier_can_not_use_double_tap_alone() {
        let mut gesture = PushGesture::new(DictationPushMode::DoubleTap, false);
        assert_eq!(gesture.down(0), Some(PushAction::Start));
        assert_eq!(gesture.up(400), Some(PushAction::Finish));
    }

    #[test]
    fn a_slow_press_after_one_tap_is_a_new_first_tap() {
        let mut gesture = PushGesture::new(DictationPushMode::DoubleTap, true);
        assert_eq!(gesture.down(0), None);
        assert_eq!(gesture.up(80), None);
        assert_eq!(gesture.down(500), None);
        assert_eq!(gesture.up(580), None);
        assert_eq!(gesture.down(700), None);
        assert_eq!(gesture.up(780), Some(PushAction::Start));
    }
}
