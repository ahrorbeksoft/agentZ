//! Times as integer milliseconds since the epoch, for `#[serde(with)]`: serde's own form of a
//! `SystemTime` (`{"secs_since_epoch": …, "nanos_since_epoch": …}`) took about 60 bytes, and
//! a thread has a dozen times, which went with every thread in every snapshot. Reads take
//! either form, so files written before still load.

use std::time::{Duration, SystemTime};

use serde::{Deserialize, Deserializer, Serialize, Serializer};

/// A time as written: milliseconds, or serde's own form of before.
#[derive(Deserialize)]
#[serde(untagged)]
enum Written {
    Millis(u64),
    Std {
        secs_since_epoch: u64,
        nanos_since_epoch: u32,
    },
}

impl Written {
    fn time(self) -> SystemTime {
        let since_epoch = match self {
            Written::Millis(millis) => Duration::from_millis(millis),
            Written::Std {
                secs_since_epoch,
                nanos_since_epoch,
            } => Duration::new(secs_since_epoch, nanos_since_epoch),
        };
        SystemTime::UNIX_EPOCH + since_epoch
    }
}

fn millis(time: &SystemTime) -> u64 {
    let since_epoch = time
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX)
}

pub fn serialize<S: Serializer>(time: &SystemTime, serializer: S) -> Result<S::Ok, S::Error> {
    millis(time).serialize(serializer)
}

pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<SystemTime, D::Error> {
    Written::deserialize(deserializer).map(Written::time)
}

/// The same for an `Option<SystemTime>`.
pub mod option {
    use super::*;

    pub fn serialize<S: Serializer>(
        time: &Option<SystemTime>,
        serializer: S,
    ) -> Result<S::Ok, S::Error> {
        time.as_ref().map(millis).serialize(serializer)
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(
        deserializer: D,
    ) -> Result<Option<SystemTime>, D::Error> {
        Option::<Written>::deserialize(deserializer).map(|time| time.map(Written::time))
    }
}

#[cfg(test)]
mod tests {
    use serde::{Deserialize, Serialize};
    use std::time::{Duration, SystemTime};

    #[derive(Debug, PartialEq, Serialize, Deserialize)]
    struct Times {
        #[serde(with = "super")]
        at: SystemTime,
        #[serde(default, with = "super::option")]
        maybe: Option<SystemTime>,
    }

    #[test]
    fn times_go_as_milliseconds_and_read_either_form() {
        let at = SystemTime::UNIX_EPOCH + Duration::from_millis(1_765_000_000_123);
        let times = Times {
            at,
            maybe: Some(at),
        };
        let json = serde_json::to_string(&times).expect("encodes");
        assert_eq!(json, r#"{"at":1765000000123,"maybe":1765000000123}"#);
        assert_eq!(
            serde_json::from_str::<Times>(&json).expect("decodes"),
            times
        );

        let before = r#"{"at":{"secs_since_epoch":1765000000,"nanos_since_epoch":123456789},
            "maybe":null}"#;
        let read: Times = serde_json::from_str(before).expect("decodes");
        assert_eq!(
            read.at,
            SystemTime::UNIX_EPOCH + Duration::new(1_765_000_000, 123_456_789)
        );
        assert_eq!(read.maybe, None);
        let missing: Times = serde_json::from_str(r#"{"at":5}"#).expect("decodes");
        assert_eq!(missing.maybe, None);
    }
}
