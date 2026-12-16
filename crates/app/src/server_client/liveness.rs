//! Telling a live connection from a dead one (herdr's health check, `design/connections`
//! topic 5 A), so a slow link isn't taken for a dead server: any frame that comes in, an
//! event, an answer or a part of a big message, shows the server is there. Only after a quiet
//! spell is a ping sent, and the connection is given up on once nothing at all has come for a
//! while after it: longer over Cloud Relay, whose round trips through Cloudflare can take
//! half a second and whose links are often slow.

use std::time::Duration;

use agentz_client::routes::RouteKind;
use web_time::Instant;

/// How often the connection is looked at.
pub(super) const CHECK_INTERVAL: Duration = Duration::from_secs(1);
/// How long a connection may be quiet before it's pinged.
const QUIET_BEFORE_PING: Duration = Duration::from_secs(5);

/// How long after a ping with nothing coming in the connection is given up on.
fn timeout(route: RouteKind) -> Duration {
    match route {
        RouteKind::Local => super::PING_TIMEOUT,
        RouteKind::ThisNetwork | RouteKind::Tailscale | RouteKind::Ssh => Duration::from_secs(15),
        RouteKind::Relay => Duration::from_secs(30),
    }
}

/// What to do about the connection now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Verdict {
    Fine,
    /// Quiet for a while: send a ping, whose answer is a frame.
    Ping,
    /// Nothing came in for the timeout after a ping.
    Dead,
}

pub(super) struct Liveness {
    timeout: Duration,
    /// When the ping still waiting for any frame was sent.
    pinged_at: Option<Instant>,
}

impl Liveness {
    pub(super) fn new(route: RouteKind) -> Self {
        Self {
            timeout: timeout(route),
            pinged_at: None,
        }
    }

    /// Looks at the connection, whose last frame came `since_last_frame` ago.
    pub(super) fn check(&mut self, since_last_frame: Duration, now: Instant) -> Verdict {
        if let Some(pinged_at) = self.pinged_at {
            let since_ping = now.saturating_duration_since(pinged_at);
            if since_last_frame <= since_ping {
                // Something came after the ping, or with it where the clock can't tell
                // them apart (a browser's is coarse): alive.
                self.pinged_at = None;
            } else if since_ping >= self.timeout {
                return Verdict::Dead;
            } else {
                return Verdict::Fine;
            }
        }
        if since_last_frame >= QUIET_BEFORE_PING {
            self.pinged_at = Some(now);
            return Verdict::Ping;
        }
        Verdict::Fine
    }

    /// Asked to check now (the Mac woke, or a send waits): a ping that must be answered, or
    /// followed by anything, within the timeout. `false` when one is out already.
    pub(super) fn ping_now(&mut self, now: Instant) -> bool {
        if self.pinged_at.is_some() {
            return false;
        }
        self.pinged_at = Some(now);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::PING_TIMEOUT;
    use super::*;

    /// Plays a connection second by second: `frame_at` says whether a frame comes in that
    /// second. Returns the second it was given up on, if it was.
    fn play(route: RouteKind, seconds: u64, frame_at: impl Fn(u64) -> bool) -> Option<u64> {
        let start = Instant::now();
        let mut liveness = Liveness::new(route);
        let mut last_frame = 0;
        for second in 0..seconds {
            if frame_at(second) {
                last_frame = second;
            }
            let now = start + Duration::from_secs(second);
            let since_last_frame = Duration::from_secs(second - last_frame);
            if liveness.check(since_last_frame, now) == Verdict::Dead {
                return Some(second);
            }
        }
        None
    }

    /// A big download over a slow relay: a part of the message every eight seconds, and the
    /// ping's answer stuck behind it. It's never given up on, while the old rule (a pong
    /// within ten seconds) would have dropped it and started the download again.
    #[test]
    fn a_slow_but_live_connection_is_kept() {
        assert_eq!(play(RouteKind::Relay, 600, |second| second % 8 == 0), None);
        // Parts 25 seconds apart, over a relay: still alive.
        assert_eq!(play(RouteKind::Relay, 600, |second| second % 25 == 0), None);
        assert_eq!(
            play(RouteKind::Tailscale, 600, |second| second % 12 == 0),
            None
        );
    }

    #[test]
    fn a_silent_connection_is_given_up_on_after_a_ping() {
        // The last frame at 0: pinged at 5, given up on once the timeout passed after it.
        assert_eq!(play(RouteKind::Local, 60, |second| second == 0), Some(15));
        assert_eq!(
            play(RouteKind::Tailscale, 60, |second| second == 0),
            Some(20)
        );
        assert_eq!(play(RouteKind::Relay, 60, |second| second == 0), Some(35));
    }

    #[test]
    fn quiet_is_pinged_once_until_something_comes() {
        let start = Instant::now();
        let mut liveness = Liveness::new(RouteKind::Relay);
        assert_eq!(liveness.check(Duration::ZERO, start), Verdict::Fine);
        let at = |seconds| start + Duration::from_secs(seconds);
        assert_eq!(liveness.check(Duration::from_secs(5), at(5)), Verdict::Ping);
        assert_eq!(liveness.check(Duration::from_secs(9), at(9)), Verdict::Fine);
        // The answer came at 10.
        assert_eq!(
            liveness.check(Duration::from_secs(1), at(11)),
            Verdict::Fine
        );
        assert_eq!(
            liveness.check(Duration::from_secs(5), at(15)),
            Verdict::Ping
        );
        assert!(!liveness.ping_now(at(16)));
    }

    /// This machine's server answers within the clock's resolution of the ping: the answer
    /// reads as coming with it, which counts.
    #[test]
    fn an_answer_as_quick_as_the_clock_counts() {
        let start = Instant::now();
        let mut liveness = Liveness::new(RouteKind::Local);
        assert_eq!(liveness.check(Duration::from_secs(5), start), Verdict::Ping);
        // Its answer came at `start` too, and nothing since: quiet again, not dead.
        let timed_out = start + PING_TIMEOUT;
        assert_eq!(liveness.check(PING_TIMEOUT, timed_out), Verdict::Ping);
    }
}
