//! The options every snooze menu lists (Settings › Threads › Snooze), as t3code's
//! `SnoozePresetSetting`: a while from now, or a day and a time.

use std::fmt::{self, Display};
use std::str::FromStr;

use serde::{Deserialize, Serialize};

/// t3code's `MAX_SNOOZE_PRESETS`: more than fit a menu read at a glance.
pub const MAX_SNOOZE_OPTIONS: usize = 8;
/// t3code's `MAX_SNOOZE_PRESET_MINUTES`, 30 days.
pub const MAX_SNOOZE_MINUTES: u32 = 30 * 24 * 60;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SnoozeOption {
    /// "In 3 hours".
    After { minutes: u32 },
    /// "Tomorrow 09:00".
    At { day: SnoozeDay, time: ClockTime },
}

/// A weekday is the next one after today.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SnoozeDay {
    Today,
    Tomorrow,
    Monday,
    Tuesday,
    Wednesday,
    Thursday,
    Friday,
    Saturday,
    Sunday,
}

impl SnoozeDay {
    pub const ALL: [Self; 9] = [
        Self::Today,
        Self::Tomorrow,
        Self::Monday,
        Self::Tuesday,
        Self::Wednesday,
        Self::Thursday,
        Self::Friday,
        Self::Saturday,
        Self::Sunday,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Today => "Today",
            Self::Tomorrow => "Tomorrow",
            Self::Monday => "Monday",
            Self::Tuesday => "Tuesday",
            Self::Wednesday => "Wednesday",
            Self::Thursday => "Thursday",
            Self::Friday => "Friday",
            Self::Saturday => "Saturday",
            Self::Sunday => "Sunday",
        }
    }
}

/// A time of day, "09:00".
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct ClockTime {
    hour: u32,
    minute: u32,
}

impl ClockTime {
    pub fn new(hour: u32, minute: u32) -> Option<Self> {
        (hour < 24 && minute < 60).then_some(Self { hour, minute })
    }

    pub const fn on_the_hour(hour: u32) -> Self {
        Self {
            hour: hour % 24,
            minute: 0,
        }
    }

    pub fn hour(self) -> u32 {
        self.hour
    }

    pub fn minute(self) -> u32 {
        self.minute
    }
}

impl Display for ClockTime {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{:02}:{:02}", self.hour, self.minute)
    }
}

impl From<ClockTime> for String {
    fn from(time: ClockTime) -> Self {
        time.to_string()
    }
}

/// As it's typed: "9:00" too, with two digits of minutes.
impl FromStr for ClockTime {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        let digits = |text: &str| {
            text.chars()
                .all(|character| character.is_ascii_digit())
                .then(|| text.parse::<u32>().ok())
                .flatten()
        };
        text.trim()
            .split_once(':')
            .filter(|(hour, minute)| hour.len() <= 2 && minute.len() == 2)
            .and_then(|(hour, minute)| Self::new(digits(hour)?, digits(minute)?))
            .ok_or_else(|| format!("not a time of day, such as 09:00: {text:?}"))
    }
}

impl TryFrom<String> for ClockTime {
    type Error = String;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        text.parse()
    }
}

/// t3code's `DEFAULT_SNOOZE_PRESETS`.
pub fn default_snooze_options() -> Vec<SnoozeOption> {
    let at = |day, hour| SnoozeOption::At {
        day,
        time: ClockTime::on_the_hour(hour),
    };
    vec![
        SnoozeOption::After { minutes: 60 },
        SnoozeOption::After { minutes: 180 },
        at(SnoozeDay::Today, 18),
        at(SnoozeDay::Tomorrow, 9),
        at(SnoozeDay::Monday, 9),
    ]
}

/// Why the options can't be kept as they are, set by something other than Settings.
pub fn check_snooze_options(options: &[SnoozeOption]) -> Result<(), String> {
    if options.len() > MAX_SNOOZE_OPTIONS {
        return Err(format!("there can be {MAX_SNOOZE_OPTIONS} snooze options"));
    }
    let fits = |option: &SnoozeOption| match option {
        SnoozeOption::After { minutes } => (1..=MAX_SNOOZE_MINUTES).contains(minutes),
        SnoozeOption::At { .. } => true,
    };
    if !options.iter().all(fits) {
        return Err(format!(
            "a snooze option's minutes must be between 1 and {MAX_SNOOZE_MINUTES}"
        ));
    }
    Ok(())
}
