//! How busy the CPUs were over the last 15 seconds, which the CPU row shows and is colored by
//! (`design/december-26`, topic 10 A): a sample's 5 seconds alone would color a burst that's
//! over before it's read.

use std::collections::VecDeque;
use std::time::Duration;

const WINDOW: Duration = Duration::from_secs(15);

/// The latest readings, newest first: how long each covers and how busy the CPUs were in it,
/// from 0 to 1.
#[derive(Default)]
pub(super) struct BusyCpus {
    readings: VecDeque<(Duration, f32)>,
}

impl BusyCpus {
    /// Adds a reading over the last `span`, and says how busy the CPUs were over the window.
    /// Each reading counts for as long as it covers, as the first covers only a moment, and
    /// one the window begins in for its part in it.
    pub(super) fn add(&mut self, busy: f32, span: Duration) -> f32 {
        self.readings.push_front((span, busy));
        let mut remaining = WINDOW;
        let mut busy_seconds = 0.;
        let mut kept = 0;
        for (span, busy) in &self.readings {
            if remaining.is_zero() {
                break;
            }
            let counted = remaining.min(*span);
            busy_seconds += counted.as_secs_f32() * busy;
            remaining -= counted;
            kept += 1;
        }
        self.readings.truncate(kept);
        let covered = (WINDOW - remaining).as_secs_f32();
        if covered > 0. {
            busy_seconds / covered
        } else {
            busy
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: Duration = Duration::from_secs(5);

    fn assert_reads(average: f32, expected: f32) {
        assert!(
            (average - expected).abs() < 0.001,
            "{average}, not {expected}"
        );
    }

    #[test]
    fn averages_the_last_15_seconds() {
        let mut cpus = BusyCpus::default();
        // The first reading covers a moment, so it's soon outweighed, not a third of the row.
        assert_reads(cpus.add(1., Duration::from_millis(200)), 1.);
        assert_reads(cpus.add(0., SAMPLE), 0.2 / 5.2);
        assert_reads(cpus.add(0., SAMPLE), 0.2 / 10.2);
        // Three samples fill the window, and the moment before them is out of it.
        assert_reads(cpus.add(0.9, SAMPLE), 0.3);
        assert_reads(cpus.add(0.9, SAMPLE), 0.6);
        assert_reads(cpus.add(0.9, SAMPLE), 0.9);
        // Of a reading that took longer (a slow disk), only the window's part counts.
        assert_reads(cpus.add(0.3, Duration::from_secs(60)), 0.3);
        assert_reads(cpus.add(0.9, SAMPLE), 0.5);
    }
}
