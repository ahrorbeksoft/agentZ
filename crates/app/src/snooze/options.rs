//! What a snooze menu lists at a moment: the user's options (`AppSettings::snooze_options`)
//! with their labels and times, as t3code's `resolveSnoozePresets`.

use std::collections::HashSet;
use std::fmt::Display;
use std::time::{Duration, SystemTime};

use chrono::{DateTime, Datelike as _, Days, Local, NaiveDate, TimeDelta, TimeZone};
use projects::indefinitely;

use crate::app_settings::{ClockTime, MAX_SNOOZE_MINUTES, SnoozeDay, SnoozeOption};
use crate::times::{clock_in, moment_in};

const HOUR: u32 = 60;
const DAY: u32 = 24 * HOUR;

/// One of the snooze menu's choices.
#[derive(Clone, Debug, PartialEq)]
pub struct SnoozePreset {
    /// Names its row, for tests.
    pub id: String,
    pub label: String,
    /// The time column, which completes the label rather than repeating it: "Tomorrow" with
    /// "09:00". Empty for one with no time.
    pub when: String,
    pub until: SystemTime,
    /// Counted from when it's picked rather than from when the menu opened.
    pub after: Option<Duration>,
}

/// Why a menu leaves an option out just now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LeftOut {
    Passed,
    SameTime,
}

impl LeftOut {
    pub fn label(self) -> &'static str {
        match self {
            Self::Passed => "Passed for today",
            Self::SameTime => "Same time as another option",
        }
    }
}

/// The menu at `now`: the options, soonest first, then Indefinitely.
pub fn snooze_presets(options: &[SnoozeOption], now: SystemTime) -> Vec<SnoozePreset> {
    presets_at(options, DateTime::<Local>::from(now))
}

/// The options soonest first, those passed for today last: how Settings lists them.
pub fn sort_options(options: &mut [SnoozeOption], now: SystemTime) {
    let now = DateTime::<Local>::from(now);
    options.sort_by_cached_key(|option| {
        let wakes = resolve(option, &now).map(|preset| wake_minute(preset.until));
        (wakes.is_none(), wakes)
    });
}

/// Why each option isn't in the menu at `now`, if it isn't.
pub fn left_out(options: &[SnoozeOption], now: SystemTime) -> Vec<Option<LeftOut>> {
    let now = DateTime::<Local>::from(now);
    let mut taken = HashSet::new();
    options
        .iter()
        .map(|option| match resolve(option, &now) {
            None => Some(LeftOut::Passed),
            Some(preset) => (!taken.insert(wake_minute(preset.until))).then_some(LeftOut::SameTime),
        })
        .collect()
}

/// By the minute, as the menu shows them: a duration keeps the clock's seconds.
fn wake_minute(until: SystemTime) -> u64 {
    until
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        / 60
}

fn presets_at<Tz: TimeZone>(options: &[SnoozeOption], now: DateTime<Tz>) -> Vec<SnoozePreset>
where
    Tz::Offset: Display,
{
    let mut presets: Vec<SnoozePreset> = options
        .iter()
        .filter_map(|option| resolve(option, &now))
        .collect();
    presets.sort_by_key(|preset| wake_minute(preset.until));
    // Of two at one moment, the first in Settings.
    presets.dedup_by_key(|preset| wake_minute(preset.until));
    presets.push(SnoozePreset {
        id: "indefinitely".into(),
        label: "Indefinitely".into(),
        when: String::new(),
        until: indefinitely(),
        after: None,
    });
    presets
}

/// The option at `now`, unless its time has passed for today.
fn resolve<Tz: TimeZone>(option: &SnoozeOption, now: &DateTime<Tz>) -> Option<SnoozePreset>
where
    Tz::Offset: Display,
{
    match *option {
        SnoozeOption::After { minutes } => {
            let minutes = minutes.clamp(1, MAX_SNOOZE_MINUTES);
            let at = now.clone() + TimeDelta::minutes(minutes.into());
            Some(SnoozePreset {
                id: format!("after-{minutes}"),
                label: format!("In {}", length_label(minutes)),
                when: moment_in(at.clone(), now.clone()),
                until: at.into(),
                after: Some(Duration::from_secs(u64::from(minutes) * 60)),
            })
        }
        SnoozeOption::At { day, time } => {
            let days_ahead = days_ahead(day, now);
            // Calendar days rather than 24 hours, which land on the wrong day across a clock
            // change.
            let date = now.date_naive().checked_add_days(Days::new(days_ahead))?;
            let at = at_time(&now.timezone(), date, time, now)?;
            let label = day_label(day, days_ahead, time);
            Some(SnoozePreset {
                id: format!("{}-{time}", day.label().to_lowercase()),
                label: label.into(),
                when: if label == NEXT_WEEK {
                    // Its label doesn't say which day.
                    moment_in(at.clone(), now.clone())
                } else {
                    clock_in(at.clone())
                },
                until: at.into(),
                after: None,
            })
        }
    }
}

/// "3 hours", "90 minutes", "2 days": in the largest unit that divides it.
fn length_label(minutes: u32) -> String {
    let (amount, unit) = if minutes.is_multiple_of(DAY) {
        (minutes / DAY, "day")
    } else if minutes.is_multiple_of(HOUR) {
        (minutes / HOUR, "hour")
    } else {
        (minutes, "minute")
    };
    let plural = if amount == 1 { "" } else { "s" };
    format!("{amount} {unit}{plural}")
}

fn days_ahead<Tz: TimeZone>(day: SnoozeDay, now: &DateTime<Tz>) -> u64 {
    let from_monday = match day {
        SnoozeDay::Today => return 0,
        SnoozeDay::Tomorrow => return 1,
        SnoozeDay::Monday => 0,
        SnoozeDay::Tuesday => 1,
        SnoozeDay::Wednesday => 2,
        SnoozeDay::Thursday => 3,
        SnoozeDay::Friday => 4,
        SnoozeDay::Saturday => 5,
        SnoozeDay::Sunday => 6,
    };
    let today = u64::from(now.weekday().num_days_from_monday());
    match (from_monday + 7 - today) % 7 {
        0 => 7,
        days => days,
    }
}

const NEXT_WEEK: &str = "Next week";

/// By how far off the day is, so Monday on a Sunday reads "Tomorrow".
fn day_label(day: SnoozeDay, days_ahead: u64, time: ClockTime) -> &'static str {
    match (days_ahead, day) {
        (0, _) => match time.hour() {
            0..12 => "This morning",
            12..17 => "This afternoon",
            _ => "This evening",
        },
        (1, _) => "Tomorrow",
        (_, SnoozeDay::Monday) => NEXT_WEEK,
        // The same weekday as today: its name alone would read as today.
        (7, SnoozeDay::Tuesday) => "Next Tuesday",
        (7, SnoozeDay::Wednesday) => "Next Wednesday",
        (7, SnoozeDay::Thursday) => "Next Thursday",
        (7, SnoozeDay::Friday) => "Next Friday",
        (7, SnoozeDay::Saturday) => "Next Saturday",
        (7, SnoozeDay::Sunday) => "Next Sunday",
        _ => day.label(),
    }
}

/// `time` on `day` once it's after `now`: the first time after it where the clocks skip it, and
/// the second one where they repeat it and the first has passed.
fn at_time<Tz: TimeZone>(
    timezone: &Tz,
    day: NaiveDate,
    time: ClockTime,
    now: &DateTime<Tz>,
) -> Option<DateTime<Tz>> {
    let wanted = day.and_hms_opt(time.hour(), time.minute(), 0)?;
    let found = timezone.from_local_datetime(&wanted);
    let skipped = || {
        timezone
            .from_local_datetime(&(wanted + TimeDelta::hours(1)))
            .earliest()
    };
    [found.clone().earliest().or_else(skipped), found.latest()]
        .into_iter()
        .flatten()
        .find(|at| at > now)
}

#[cfg(test)]
mod tests {
    use chrono::Utc;

    use super::*;
    use crate::app_settings::default_snooze_options;

    /// April 2026: the 8th is a Wednesday.
    fn at(day: u32, hour: u32, minute: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 4, day, hour, minute, 0)
            .single()
            .expect("a time")
    }

    fn menu(options: &[SnoozeOption], now: DateTime<Utc>) -> Vec<(String, String)> {
        presets_at(options, now)
            .into_iter()
            .map(|preset| (preset.label, preset.when))
            .collect()
    }

    fn rows(rows: &[(&str, &str)]) -> Vec<(String, String)> {
        rows.iter()
            .map(|(label, when)| (label.to_string(), when.to_string()))
            .collect()
    }

    fn at_day(day: SnoozeDay, time: &str) -> SnoozeOption {
        SnoozeOption::At {
            day,
            time: time.parse().expect("a time"),
        }
    }

    #[test]
    fn the_default_options_are_t3codes() {
        let options = default_snooze_options();
        assert_eq!(
            menu(&options, at(8, 10, 0)),
            rows(&[
                ("In 1 hour", "11:00"),
                ("In 3 hours", "13:00"),
                ("This evening", "18:00"),
                ("Tomorrow", "09:00"),
                ("Next week", "Mon 09:00"),
                ("Indefinitely", ""),
            ])
        );
        let presets = presets_at(&options, at(8, 10, 0));
        assert_eq!(presets[3].until, SystemTime::from(at(9, 9, 0)));
        assert_eq!(presets[4].until, SystemTime::from(at(13, 9, 0)));
        // Soonest first: past the evening's hour, 3 hours off comes after midnight, on a day
        // its label doesn't say.
        assert_eq!(
            menu(&options, at(8, 22, 0)),
            rows(&[
                ("In 1 hour", "23:00"),
                ("In 3 hours", "Thu 01:00"),
                ("Tomorrow", "09:00"),
                ("Next week", "Mon 09:00"),
                ("Indefinitely", ""),
            ])
        );
        assert_eq!(
            menu(&options, at(8, 16, 30))[1],
            ("This evening".into(), "18:00".into()),
            "before In 3 hours"
        );
        // On a Sunday, next week's Monday is tomorrow, once; on a Monday, a week away.
        assert_eq!(menu(&options, at(12, 10, 0)).len(), 5);
        assert_eq!(
            menu(&options, at(6, 10, 0))[4],
            ("Next week".into(), "Apr 13 09:00".into())
        );
    }

    #[test]
    fn the_users_options_are_labeled_by_the_day_they_fall_on() {
        let options = [
            at_day(SnoozeDay::Wednesday, "8:30"),
            at_day(SnoozeDay::Friday, "14:15"),
            at_day(SnoozeDay::Thursday, "07:00"),
            at_day(SnoozeDay::Today, "11:00"),
            at_day(SnoozeDay::Today, "12:00"),
            SnoozeOption::After { minutes: 90 },
            SnoozeOption::After { minutes: 2 * DAY },
            // Passed, and the moment "In 90 minutes" has.
            at_day(SnoozeDay::Today, "09:00"),
            at_day(SnoozeDay::Today, "11:30"),
        ];
        assert_eq!(
            menu(&options, at(8, 10, 0)),
            rows(&[
                ("This morning", "11:00"),
                ("In 90 minutes", "11:30"),
                ("This afternoon", "12:00"),
                ("Tomorrow", "07:00"),
                ("In 2 days", "Fri 10:00"),
                ("Friday", "14:15"),
                ("Next Wednesday", "08:30"),
                ("Indefinitely", ""),
            ])
        );
        assert_eq!(menu(&[], at(8, 10, 0)), rows(&[("Indefinitely", "")]));
    }

    #[test]
    fn a_time_the_clocks_skip_or_repeat_still_comes() {
        use chrono::FixedOffset;

        /// A zone whose clocks go from 02:00 to 03:00 on April 9th, as in spring.
        #[derive(Clone, Copy, Debug)]
        struct Spring;

        impl TimeZone for Spring {
            type Offset = FixedOffset;

            fn from_offset(_: &FixedOffset) -> Self {
                Self
            }

            fn offset_from_local_date(
                &self,
                _: &NaiveDate,
            ) -> chrono::MappedLocalTime<FixedOffset> {
                chrono::MappedLocalTime::None
            }

            fn offset_from_local_datetime(
                &self,
                local: &chrono::NaiveDateTime,
            ) -> chrono::MappedLocalTime<FixedOffset> {
                let change = at(9, 2, 0).naive_utc();
                if *local < change {
                    FixedOffset::east_opt(0).map_or(
                        chrono::MappedLocalTime::None,
                        chrono::MappedLocalTime::Single,
                    )
                } else if *local < change + TimeDelta::hours(1) {
                    chrono::MappedLocalTime::None
                } else {
                    FixedOffset::east_opt(3600).map_or(
                        chrono::MappedLocalTime::None,
                        chrono::MappedLocalTime::Single,
                    )
                }
            }

            fn offset_from_utc_date(&self, _: &NaiveDate) -> FixedOffset {
                FixedOffset::east_opt(0).expect("an offset")
            }

            fn offset_from_utc_datetime(&self, utc: &chrono::NaiveDateTime) -> FixedOffset {
                let hours = i32::from(*utc >= at(9, 2, 0).naive_utc());
                FixedOffset::east_opt(hours * 3600).expect("an offset")
            }
        }

        let now = Spring.from_utc_datetime(&at(8, 10, 0).naive_utc());
        let skipped = presets_at(&[at_day(SnoozeDay::Tomorrow, "02:30")], now);
        assert_eq!(skipped[0].when, "03:30");
        assert_eq!(skipped[0].until, SystemTime::from(at(9, 2, 30)));
    }

    #[test]
    fn settings_say_what_the_menu_leaves_out() {
        let now = Local
            .with_ymd_and_hms(2026, 4, 8, 10, 0, 0)
            .single()
            .expect("a time")
            .into();
        let mut options = vec![
            at_day(SnoozeDay::Today, "09:00"),
            at_day(SnoozeDay::Today, "13:00"),
            SnoozeOption::After { minutes: 180 },
            SnoozeOption::After { minutes: 60 },
        ];
        assert_eq!(
            left_out(&options, now),
            [Some(LeftOut::Passed), None, Some(LeftOut::SameTime), None]
        );
        sort_options(&mut options, now);
        assert_eq!(
            options,
            [
                SnoozeOption::After { minutes: 60 },
                at_day(SnoozeDay::Today, "13:00"),
                SnoozeOption::After { minutes: 180 },
                at_day(SnoozeDay::Today, "09:00"),
            ]
        );
    }
}
