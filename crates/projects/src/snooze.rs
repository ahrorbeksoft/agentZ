//! Snoozing with no time to come back at.

use std::time::{Duration, SystemTime};

/// The last second of the year 9999, in seconds since the epoch.
const FAR_AWAY: Duration = Duration::from_secs(253_402_300_799);

/// The wake time of a thread snoozed until the user wakes it: one so far away it never comes,
/// as t3code's `INDEFINITE_SNOOZE_UNTIL`, so what compares and orders wake times needs no
/// case for it.
pub fn indefinitely() -> SystemTime {
    SystemTime::UNIX_EPOCH + FAR_AWAY
}

/// Whether a thread snoozed until `until` has no time to come back at.
pub fn is_indefinite(until: SystemTime) -> bool {
    until >= indefinitely()
}
