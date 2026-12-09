//! How long an account's timed reads wait after a read fails, as OpenUsage's
//! `RefreshBackoff` has them: 5 minutes, doubling with each failure in a row up to an hour;
//! an hour after a refused login; and as long as the vendor asks after an HTTP 429 (up to an
//! hour, doubling when it doesn't say).

use std::time::{Duration, SystemTime};

use crate::accounts::RateLimited;

const FIRST_WAIT: Duration = Duration::from_secs(5 * 60);
const LONGEST_WAIT: Duration = Duration::from_secs(60 * 60);
const AFTER_REFUSED_LOGIN: Duration = LONGEST_WAIT;

/// How a read failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::server) enum ReadFailure {
    /// The reader failed: the vendor didn't answer, or its answer wasn't a read.
    Failed,
    /// The vendor asked for fewer requests (HTTP 429), and maybe for how long.
    RateLimited(Option<Duration>),
    /// The account's login was refused: it reads as logged out.
    LoginRefused,
}

impl ReadFailure {
    pub(in crate::server) fn of(error: &anyhow::Error) -> Self {
        match error.downcast_ref::<RateLimited>() {
            Some(rate_limited) => ReadFailure::RateLimited(rate_limited.retry_after),
            None => ReadFailure::Failed,
        }
    }
}

/// The failures in a row of an account's reads, and when a timed read may try again.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(in crate::server) struct UsageBackoff {
    failures: u32,
    pub(in crate::server) retry_at: SystemTime,
}

impl UsageBackoff {
    pub(in crate::server) fn after(
        failure: ReadFailure,
        previous: Option<&UsageBackoff>,
        now: SystemTime,
    ) -> Self {
        let failures = previous.map_or(0, |previous| previous.failures) + 1;
        let wait = match failure {
            ReadFailure::Failed | ReadFailure::RateLimited(None) => doubling(failures),
            ReadFailure::RateLimited(Some(retry_after)) => retry_after.min(LONGEST_WAIT),
            ReadFailure::LoginRefused => AFTER_REFUSED_LOGIN,
        };
        UsageBackoff {
            failures,
            retry_at: now + wait,
        }
    }

    /// Whether a timed read waits still. One the user asks for never does.
    pub(in crate::server) fn holds(&self, now: SystemTime) -> bool {
        now < self.retry_at
    }
}

fn doubling(failures: u32) -> Duration {
    let doublings = failures.saturating_sub(1).min(16);
    (FIRST_WAIT * 2u32.pow(doublings)).min(LONGEST_WAIT)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn waits(failures: &[ReadFailure]) -> Vec<u64> {
        let now = SystemTime::UNIX_EPOCH;
        let mut backoff: Option<UsageBackoff> = None;
        failures
            .iter()
            .map(|failure| {
                let next = UsageBackoff::after(*failure, backoff.as_ref(), now);
                backoff = Some(next);
                next.retry_at
                    .duration_since(now)
                    .expect("after now")
                    .as_secs()
                    / 60
            })
            .collect()
    }

    #[test]
    fn failures_wait_five_minutes_doubling_up_to_an_hour() {
        assert_eq!(
            waits(&[ReadFailure::Failed; 7]),
            [5, 10, 20, 40, 60, 60, 60]
        );
        assert_eq!(waits(&[ReadFailure::Failed; 40]).last(), Some(&60));
    }

    #[test]
    fn a_refused_login_is_tried_once_an_hour() {
        assert_eq!(
            waits(&[ReadFailure::LoginRefused, ReadFailure::LoginRefused]),
            [60, 60]
        );
    }

    #[test]
    fn a_rate_limit_waits_as_long_as_asked_up_to_an_hour() {
        let asked =
            |minutes: u64| ReadFailure::RateLimited(Some(Duration::from_secs(minutes * 60)));
        assert_eq!(waits(&[asked(2), asked(90)]), [2, 60]);
        assert_eq!(
            waits(&[ReadFailure::Failed, ReadFailure::RateLimited(None)]),
            [5, 10]
        );
    }

    #[test]
    fn a_rate_limit_is_told_from_other_failures() {
        let rate_limited = anyhow::Error::new(RateLimited {
            retry_after: Some(Duration::from_secs(30)),
        })
        .context("requesting https://example.com")
        .context("reading the usage");
        assert_eq!(
            ReadFailure::of(&rate_limited),
            ReadFailure::RateLimited(Some(Duration::from_secs(30)))
        );
        assert_eq!(
            ReadFailure::of(&anyhow::anyhow!("it exited with 1")),
            ReadFailure::Failed
        );
    }

    #[test]
    fn it_holds_until_the_retry() {
        let now = SystemTime::UNIX_EPOCH;
        let backoff = UsageBackoff::after(ReadFailure::Failed, None, now);
        assert!(backoff.holds(now + Duration::from_secs(299)));
        assert!(!backoff.holds(now + Duration::from_secs(300)));
    }
}
