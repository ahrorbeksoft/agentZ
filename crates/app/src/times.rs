//! How agentZ writes times, in one place (design/consistency, topic 11): how long something
//! runs or took ([`format_elapsed`], [`format_working`], [`format_duration`]) or still has to go
//! ([`format_span`]), when it was or will be ([`format_moment`]), and how long ago it was
//! ([`format_ago`], and [`format_relative_time`] where there's only room for "5m").

use std::fmt::Display;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Datelike as _, Local, TimeZone};

const MINUTE: u64 = 60;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;
const WEEK: u64 = 7 * DAY;

/// Under this, what finished has tenths of a second: "8.4s".
const TENTHS_UNDER: Duration = Duration::from_secs(10);

const CLOCK: &str = "%H:%M";

/// How long something has run, as the running turn's line says it: "42s", "5m 12s", "1h 12m".
pub(crate) fn format_elapsed(duration: Duration) -> String {
    let seconds = duration.as_secs();
    match seconds {
        0..MINUTE => format!("{seconds}s"),
        MINUTE..HOUR => format!("{}m {}s", seconds / MINUTE, seconds % MINUTE),
        _ => format!("{}h {}m", seconds / HOUR, seconds % HOUR / MINUTE),
    }
}

/// How long a thread has worked, as its card says it: "42s", "5m", "1h 12m". Whole minutes
/// after the first (t3code's `formatWorkingDurationLabel`), so a list of them stands still.
pub(crate) fn format_working(duration: Duration) -> String {
    let seconds = duration.as_secs();
    match seconds {
        0..MINUTE => format!("{seconds}s"),
        MINUTE..HOUR => format!("{}m", seconds / MINUTE),
        _ => format!("{}h {}m", seconds / HOUR, seconds % HOUR / MINUTE),
    }
}

/// How long until [`format_working`] says something else.
pub(crate) fn until_working_changes(duration: Duration) -> Duration {
    let step = if duration.as_secs() < MINUTE {
        1_000
    } else {
        u128::from(MINUTE) * 1_000
    };
    let left = step - duration.as_millis() % step;
    Duration::from_millis(u64::try_from(left).unwrap_or(1_000))
}

/// How long something took that has finished, a turn, a call or a subthread:
/// [`format_elapsed`], with tenths under 10 seconds, "8.4s". What still runs has none, which
/// would flicker.
pub(crate) fn format_duration(duration: Duration) -> String {
    if duration >= TENTHS_UNDER {
        return format_elapsed(duration);
    }
    // Cut as the running clock's seconds are, so it never says more than that did.
    let tenths = (duration.as_millis() / 100).max(1);
    format!("{}.{}s", tenths / 10, tenths % 10)
}

/// What lasts hours or days, as until a limit resets or since a server started: "2d 3h",
/// "2h 13m", "12m", and "under 1m" rather than "0m".
pub(crate) fn format_span(duration: Duration) -> String {
    let seconds = duration.as_secs();
    match seconds {
        0..MINUTE => "under 1m".to_string(),
        MINUTE..HOUR => format!("{}m", seconds / MINUTE),
        HOUR..DAY => format!("{}h {}m", seconds / HOUR, seconds % HOUR / MINUTE),
        _ => format!("{}d {}h", seconds / DAY, seconds % DAY / HOUR),
    }
}

/// t3code's countdown on a snoozed row, as short as the ages of the rows around it: "45m",
/// "3h", "2d", rounded up, so it never reads "0m" while the thread is still away, and "∞" with
/// no time to come back at.
pub(crate) fn format_time_left(until: SystemTime, now: SystemTime) -> String {
    if projects::is_indefinite(until) {
        return "∞".to_string();
    }
    let remaining = until.duration_since(now).unwrap_or_default();
    if remaining.is_zero() {
        return "now".to_string();
    }
    let rounded_up = |unit: u64| remaining.as_millis().div_ceil(u128::from(unit) * 1_000);
    match remaining.as_secs() {
        0..HOUR => format!("{}m", rounded_up(MINUTE).max(1)),
        HOUR..DAY => format!("{}h", rounded_up(HOUR)),
        _ => format!("{}d", rounded_up(DAY)),
    }
}

/// When something was or will be, here: "14:02" today, "Sat 14:02" within a week, "Dec 20
/// 14:02" further off, "Dec 20, 2025 14:02" in another year.
pub(crate) fn format_moment(at: SystemTime, now: SystemTime) -> String {
    moment_in(DateTime::<Local>::from(at), DateTime::<Local>::from(now))
}

/// [`format_moment`] in the times' own zone.
pub(crate) fn moment_in<Tz: TimeZone>(at: DateTime<Tz>, now: DateTime<Tz>) -> String
where
    Tz::Offset: Display,
{
    // Calendar days rather than 24 hours: a clock change makes a day an hour shorter or longer.
    let days = (at.date_naive() - now.date_naive()).num_days().abs();
    let day = match days {
        0 => return clock_in(at),
        // A week off is the same weekday again.
        1..7 => "%a",
        _ if at.year() == now.year() => "%b %-d",
        _ => "%b %-d, %Y",
    };
    format!("{} {}", at.format(day), clock_in(at))
}

/// The clock alone, "09:00", for a time whose day is said beside it ("Tomorrow").
pub(crate) fn clock_in<Tz: TimeZone>(at: DateTime<Tz>) -> String
where
    Tz::Offset: Display,
{
    at.format(CLOCK).to_string()
}

/// A moment with its date, however near: "Dec 21 14:05". For a window's two ends, where a
/// weekly one's would both read "Mon 14:05".
pub(crate) fn format_dated_moment(at: SystemTime) -> String {
    let at = DateTime::<Local>::from(at);
    format!("{} {}", at.format("%b %-d"), clock_in(at))
}

/// How long ago something was, in a list's narrow column: "now", "5m", "3h", "2d", "2w". A time
/// still to come, by a machine whose clock is ahead, is "now".
pub(crate) fn format_relative_time(time: SystemTime, now: SystemTime) -> String {
    let seconds = now.duration_since(time).unwrap_or_default().as_secs();
    match seconds {
        0..MINUTE => "now".to_string(),
        MINUTE..HOUR => format!("{}m", seconds / MINUTE),
        HOUR..DAY => format!("{}h", seconds / HOUR),
        DAY..WEEK => format!("{}d", seconds / DAY),
        _ => format!("{}w", seconds / WEEK),
    }
}

/// How long ago something was: "just now", "5m ago", "3h ago", "2d ago", "2w ago".
pub(crate) fn format_ago(time: SystemTime, now: SystemTime) -> String {
    match format_relative_time(time, now).as_str() {
        "now" => "just now".to_string(),
        age => format!("{age} ago"),
    }
}

/// [`format_ago`] for what's checked every few seconds, as a machine's routes are: "12s ago".
pub(crate) fn format_seconds_ago(time: SystemTime, now: SystemTime) -> String {
    match now.duration_since(time).unwrap_or_default().as_secs() {
        seconds @ 5..MINUTE => format!("{seconds}s ago"),
        _ => format_ago(time, now),
    }
}

#[cfg(test)]
mod tests {
    use std::time::UNIX_EPOCH;

    use chrono::{FixedOffset, NaiveDate, Utc};

    use super::*;

    const SECOND: Duration = Duration::from_secs(1);

    #[test]
    fn a_time_has_seconds_up_to_an_hour() {
        let said = |seconds| format_elapsed(Duration::from_secs(seconds));
        assert_eq!(said(0), "0s");
        assert_eq!(said(59), "59s");
        assert_eq!(said(60), "1m 0s");
        assert_eq!(said(HOUR - 1), "59m 59s");
        assert_eq!(said(HOUR), "1h 0m");
        assert_eq!(said(HOUR + 12 * MINUTE + 40), "1h 12m");
        // What's running counts whole seconds; tenths are for what took under ten of them.
        assert_eq!(format_elapsed(Duration::from_millis(8_460)), "8s");
        let took = |milliseconds| format_duration(Duration::from_millis(milliseconds));
        assert_eq!(took(0), "0.1s");
        assert_eq!(took(1_240), "1.2s");
        assert_eq!(took(9_999), "9.9s");
        assert_eq!(took(10_000), "10s");
        assert_eq!(took(72_900), "1m 12s");
    }

    /// A card's time stands still between the moments it's drawn again at.
    #[test]
    fn a_working_time_is_drawn_again_as_it_changes() {
        let mut worked = Duration::from_millis(58_400);
        let mut said = Vec::new();
        for _ in 0..4 {
            said.push(format_working(worked));
            let wait = until_working_changes(worked);
            let just_before = worked + wait - Duration::from_millis(1);
            assert_eq!(format_working(just_before), format_working(worked));
            worked += wait;
        }
        assert_eq!(said, ["58s", "59s", "1m", "2m"]);
        assert_eq!(
            format_working(Duration::from_secs(HOUR + 12 * MINUTE + 59)),
            "1h 12m"
        );
    }

    #[test]
    fn what_is_still_to_come_never_reads_as_over() {
        let said = |seconds| format_span(Duration::from_secs(seconds));
        assert_eq!(said(59), "under 1m");
        assert_eq!(said(60), "1m");
        assert_eq!(said(HOUR), "1h 0m");
        assert_eq!(said(DAY - 1), "23h 59m");
        assert_eq!(said(2 * DAY + 3 * HOUR + 59 * MINUTE), "2d 3h");

        let now = UNIX_EPOCH + SECOND * 1_000_000;
        let left = |seconds| format_time_left(now + SECOND * seconds, now);
        assert_eq!(left(1), "1m");
        assert_eq!(format_time_left(now + SECOND / 10_000, now), "1m");
        assert_eq!(left(61), "2m");
        assert_eq!(left(3_600), "1h");
        assert_eq!(left(90_000), "2d");
        assert_eq!(format_time_left(now - SECOND, now), "now");
    }

    fn at<Tz: TimeZone>(
        zone: &Tz,
        (year, month, day): (i32, u32, u32),
        hour: u32,
        minute: u32,
    ) -> DateTime<Tz> {
        let time = NaiveDate::from_ymd_opt(year, month, day)
            .and_then(|day| day.and_hms_opt(hour, minute, 0))
            .expect("a time");
        zone.from_local_datetime(&time).earliest().expect("a time")
    }

    /// A Sunday, December 27, 2026, at 08:12, as in the design's pictures.
    #[test]
    fn a_moment_says_its_day_by_how_far_off_it_is() {
        let now = at(&Utc, (2026, 12, 27), 8, 12);
        let said = |date, hour, minute| moment_in(at(&Utc, date, hour, minute), now);
        assert_eq!(said((2026, 12, 27), 0, 5), "00:05");
        assert_eq!(said((2026, 12, 27), 23, 59), "23:59");
        // Yesterday by the calendar, though under 24 hours ago, and tomorrow.
        assert_eq!(said((2026, 12, 26), 14, 2), "Sat 14:02");
        assert_eq!(said((2026, 12, 28), 8, 5), "Mon 08:05");
        assert_eq!(said((2026, 12, 21), 14, 2), "Mon 14:02");
        // A week off, a weekday would be today's.
        assert_eq!(said((2026, 12, 20), 14, 2), "Dec 20 14:02");
        assert_eq!(said((2027, 1, 2), 9, 0), "Sat 09:00");
        assert_eq!(said((2027, 1, 3), 9, 0), "Jan 3, 2027 09:00");
        assert_eq!(said((2025, 12, 20), 14, 2), "Dec 20, 2025 14:02");
    }

    #[test]
    fn a_moment_is_on_the_day_it_has_here() {
        // 23:30 in UTC is already the next day an hour to the east.
        let east = FixedOffset::east_opt(3_600).expect("an offset");
        let now = at(&Utc, (2026, 12, 27), 23, 45);
        let message = at(&Utc, (2026, 12, 27), 22, 50);
        assert_eq!(moment_in(message, now), "22:50");
        assert_eq!(
            moment_in(message.with_timezone(&east), now.with_timezone(&east)),
            "Sun 23:50"
        );
    }

    #[test]
    fn an_age_goes_from_now_to_weeks() {
        let now = UNIX_EPOCH + SECOND * 100_000_000;
        let ago = |seconds: u64| format_ago(now - Duration::from_secs(seconds), now);
        assert_eq!(ago(59), "just now");
        assert_eq!(ago(60), "1m ago");
        assert_eq!(ago(HOUR - 1), "59m ago");
        assert_eq!(ago(HOUR), "1h ago");
        assert_eq!(ago(DAY - 1), "23h ago");
        assert_eq!(ago(DAY), "1d ago");
        assert_eq!(ago(WEEK - 1), "6d ago");
        assert_eq!(ago(WEEK), "1w ago");
        assert_eq!(ago(15 * DAY), "2w ago");
        assert_eq!(format_relative_time(now - SECOND * 5, now), "now");
        assert_eq!(format_relative_time(now - SECOND * 300, now), "5m");

        let checked = |seconds| format_seconds_ago(now - SECOND * seconds, now);
        assert_eq!(checked(4), "just now");
        assert_eq!(checked(12), "12s ago");
        assert_eq!(checked(59), "59s ago");
        assert_eq!(checked(60), "1m ago");
    }

    /// Another machine's clock can be ahead of this one's: what it wrote just now is an hour
    /// from now here.
    #[test]
    fn a_clock_an_hour_ahead_wrote_it_just_now() {
        let now = UNIX_EPOCH + SECOND * 1_000_000;
        let written = now + Duration::from_secs(HOUR);
        assert_eq!(format_relative_time(written, now), "now");
        assert_eq!(format_ago(written, now), "just now");
        assert_eq!(format_seconds_ago(written, now), "just now");
    }
}
