//! Whether the machine is short of memory or disk, graded as t3code's
//! `HostResources.nextPressureLevels` grades it: Linux PSI or macOS's memory pressure level,
//! and how little room is left on agentZ's disk, each with hysteresis so a level doesn't
//! flicker. t3code's levels for work waiting on a CPU or on storage aren't ported: the CPU row
//! is colored by how busy it is (`design/december-26`, topic 10 A).

use agentz_protocol::machine_load::{MachinePressure, PressureLevel};

/// A level is left only well below where it was entered, so it does not flicker.
const EXIT_RATIO: f64 = 0.4;
/// A disk's level is left only with a quarter more room than it was entered at.
const DISK_EXIT_MARGIN: f64 = 1.25;
const GIB: f64 = (1u64 << 30) as f64;
/// A kind that can't be read for this many samples in a row is calm again, so a vanished
/// mount or a failed read doesn't leave a warning up long after it ended.
const MAX_UNREAD_SAMPLES: u32 = 6;

/// One reading of what the levels are graded from; `None` where it couldn't be read.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct PressureSample {
    /// Linux PSI avg10 percentages for memory.
    pub(crate) memory_some: Option<f64>,
    pub(crate) memory_full: Option<f64>,
    /// macOS `kern.memorystatus_vm_pressure_level`: 1 normal, 2 warning, 4 critical.
    pub(crate) darwin_memory_level: Option<i32>,
    pub(crate) disk_free_bytes: Option<u64>,
    pub(crate) disk_total_bytes: Option<u64>,
}

fn holds(previous: PressureLevel, level: PressureLevel, value: f64, threshold: f64) -> bool {
    value
        >= if previous >= level {
            threshold * EXIT_RATIO
        } else {
            threshold
        }
}

fn grade(previous: PressureLevel, value: Option<f64>, elevated: f64, severe: f64) -> PressureLevel {
    let Some(value) = value else {
        return PressureLevel::None;
    };
    if holds(previous, PressureLevel::Severe, value, severe) {
        PressureLevel::Severe
    } else if holds(previous, PressureLevel::Elevated, value, elevated) {
        PressureLevel::Elevated
    } else {
        PressureLevel::None
    }
}

/// Elevated under min(20 GiB, 15%) free, severe under min(5 GiB, 5%).
pub(crate) fn disk_level(previous: PressureLevel, free: u64, total: u64) -> PressureLevel {
    let free = free as f64;
    let total = total as f64;
    let below = |level: PressureLevel, limit: f64| {
        free < if previous >= level {
            limit * DISK_EXIT_MARGIN
        } else {
            limit
        }
    };
    if below(PressureLevel::Severe, (5. * GIB).min(total * 0.05)) {
        PressureLevel::Severe
    } else if below(PressureLevel::Elevated, (20. * GIB).min(total * 0.15)) {
        PressureLevel::Elevated
    } else {
        PressureLevel::None
    }
}

/// The next levels after `previous`, given a sample. A kind that couldn't be read keeps its
/// level.
pub(crate) fn next_pressure_levels(
    previous: MachinePressure,
    sample: &PressureSample,
) -> MachinePressure {
    let memory_read = sample.memory_some.is_some()
        || sample.memory_full.is_some()
        || sample.darwin_memory_level.is_some();
    let memory = if memory_read {
        let darwin = match sample.darwin_memory_level {
            Some(level) if level >= 4 => PressureLevel::Severe,
            Some(level) if level >= 2 => PressureLevel::Elevated,
            _ => PressureLevel::None,
        };
        [
            grade(previous.memory, sample.memory_some, 10., f64::INFINITY),
            grade(previous.memory, sample.memory_full, 2., 10.),
            darwin,
        ]
        .into_iter()
        .max()
        .unwrap_or_default()
    } else {
        previous.memory
    };
    let disk = match (sample.disk_free_bytes, sample.disk_total_bytes) {
        (Some(free), Some(total)) => disk_level(previous.disk, free, total),
        _ => previous.disk,
    };
    MachinePressure { memory, disk }
}

/// The levels across samples, and how many samples in a row each kind went unread.
#[derive(Default)]
pub(crate) struct PressureGrader {
    levels: MachinePressure,
    /// Memory and disk.
    unread: [u32; 2],
}

impl PressureGrader {
    pub(crate) fn grade(&mut self, sample: &PressureSample) -> MachinePressure {
        let read = [
            sample.memory_some.is_some()
                || sample.memory_full.is_some()
                || sample.darwin_memory_level.is_some(),
            sample.disk_free_bytes.is_some() && sample.disk_total_bytes.is_some(),
        ];
        for (unread, read) in self.unread.iter_mut().zip(read) {
            *unread = if read { 0 } else { *unread + 1 };
        }
        let graded = next_pressure_levels(self.levels, sample);
        let stale = |index: usize, level: PressureLevel| {
            if self.unread[index] >= MAX_UNREAD_SAMPLES {
                PressureLevel::None
            } else {
                level
            }
        };
        self.levels = MachinePressure {
            memory: stale(0, graded.memory),
            disk: stale(1, graded.disk),
        };
        self.levels
    }
}

/// A PSI file's `some` or `full` average over `window` (`avg10`, `avg60`), in percent.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) fn psi_average(text: &str, kind: &str, window: &str) -> Option<f64> {
    let line = text
        .lines()
        .find(|line| line.split_whitespace().next() == Some(kind))?;
    line.split_whitespace()
        .find_map(|field| field.strip_prefix(window)?.strip_prefix('='))?
        .parse()
        .ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use PressureLevel::{Elevated, None as Calm, Severe};

    const GIB: u64 = 1 << 30;

    /// t3code's `quiet`: a host where everything reads and nothing waits.
    fn quiet() -> PressureSample {
        PressureSample {
            memory_some: Some(0.),
            memory_full: Some(0.),
            darwin_memory_level: None,
            disk_free_bytes: Some(500 * GIB),
            disk_total_bytes: Some(1000 * GIB),
        }
    }

    fn levels(memory: PressureLevel, disk: PressureLevel) -> MachinePressure {
        MachinePressure { memory, disk }
    }

    fn calm() -> MachinePressure {
        MachinePressure::default()
    }

    #[test]
    fn grades_samples_as_t3code_does() {
        let cases = [
            ("a quiet host", calm(), quiet(), calm()),
            (
                "brief memory stalls",
                calm(),
                PressureSample {
                    memory_some: Some(12.),
                    ..quiet()
                },
                levels(Elevated, Calm),
            ),
            (
                "macOS critical memory pressure",
                calm(),
                PressureSample {
                    darwin_memory_level: Some(4),
                    ..PressureSample::default()
                },
                levels(Severe, Calm),
            ),
            (
                "macOS memory pressure warning",
                calm(),
                PressureSample {
                    darwin_memory_level: Some(2),
                    ..PressureSample::default()
                },
                levels(Elevated, Calm),
            ),
            (
                "macOS normal memory pressure",
                levels(Severe, Calm),
                PressureSample {
                    darwin_memory_level: Some(1),
                    ..PressureSample::default()
                },
                calm(),
            ),
            (
                "a disk under 5 GiB free",
                calm(),
                PressureSample {
                    disk_free_bytes: Some(4 * GIB),
                    ..quiet()
                },
                levels(Calm, Severe),
            ),
            (
                "a sample where nothing could be read",
                levels(Severe, Elevated),
                PressureSample::default(),
                levels(Severe, Elevated),
            ),
        ];
        for (name, previous, sample, expected) in cases {
            assert_eq!(next_pressure_levels(previous, &sample), expected, "{name}");
        }
    }

    #[test]
    fn disk_levels_follow_free_room_with_a_margin_to_leave() {
        let total = 1000 * GIB;
        // 20 GiB is less than 15% of a terabyte, and 5 GiB less than 5%.
        assert_eq!(disk_level(Calm, 21 * GIB, total), Calm);
        assert_eq!(disk_level(Calm, 19 * GIB, total), Elevated);
        assert_eq!(disk_level(Calm, 4 * GIB, total), Severe);
        // Left only with a quarter more room: 25 GiB and 6.25 GiB.
        assert_eq!(disk_level(Elevated, 24 * GIB, total), Elevated);
        assert_eq!(disk_level(Elevated, 26 * GIB, total), Calm);
        assert_eq!(disk_level(Severe, 6 * GIB, total), Severe);
        assert_eq!(disk_level(Severe, 7 * GIB, total), Elevated);
        // A small disk's limits are its shares: 15% and 5% of 64 GiB.
        assert_eq!(disk_level(Calm, 9 * GIB, 64 * GIB), Elevated);
        assert_eq!(disk_level(Calm, 3 * GIB, 64 * GIB), Severe);
    }

    #[test]
    fn a_level_that_stops_being_read_ends() {
        // macOS stops answering after a critical level: the warning must not outlive it.
        let mut grader = PressureGrader::default();
        let critical = PressureSample {
            darwin_memory_level: Some(4),
            ..PressureSample::default()
        };
        assert_eq!(grader.grade(&critical).memory, Severe);
        for _ in 1..MAX_UNREAD_SAMPLES {
            assert_eq!(grader.grade(&PressureSample::default()).memory, Severe);
        }
        assert_eq!(grader.grade(&PressureSample::default()).memory, Calm);
    }

    #[test]
    fn reads_psi_averages() {
        let text = "some avg10=12.50 avg60=3.00 avg300=0.00 total=1\n\
                    full avg10=0.40 avg60=0.10 avg300=0.00 total=1\n";
        assert_eq!(psi_average(text, "some", "avg10"), Some(12.5));
        assert_eq!(psi_average(text, "full", "avg60"), Some(0.1));
        assert_eq!(psi_average("", "some", "avg10"), None);
    }
}
