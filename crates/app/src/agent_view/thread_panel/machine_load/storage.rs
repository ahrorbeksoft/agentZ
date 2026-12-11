//! What the Disk row shows (t3code's `ThreadDetailsMachineLoad.logic.ts`): the gauge's disk
//! and every local disk, and bytes written as t3code's `formatBytes` writes them.

use agentz_protocol::machine_load::MachineLoad;

/// A share from 0 to 1 as a whole percentage.
pub(super) fn percent_of(fraction: f64) -> u32 {
    (fraction.clamp(0., 1.) * 100.).round() as u32
}

fn percent_used(used: u64, total: u64) -> u32 {
    if total > 0 {
        percent_of(used as f64 / total as f64)
    } else {
        0
    }
}

/// Rounded to two decimals under 10, one under 100, none above, as t3code's `roundScaled`.
fn round_scaled(value: f64) -> (f64, usize) {
    let two_decimals = (value * 100.).round() / 100.;
    if two_decimals < 10. {
        return (two_decimals, 2);
    }
    let one_decimal = (value * 10.).round() / 10.;
    if one_decimal < 100. {
        return (one_decimal, 1);
    }
    (value.round(), 0)
}

/// Rounded to one decimal under 10 and none above, its zero dropped: the panel's shorter
/// values past the text size it grows with ("6.9", "8", "191").
fn round_short(value: f64) -> (f64, usize) {
    let one_decimal = (value * 10.).round() / 10.;
    if one_decimal < 10. && one_decimal.fract() != 0. {
        return (one_decimal, 1);
    }
    (value.round(), 0)
}

/// `value` in its unit, as `round` rounds it: the number and the unit.
fn scale_bytes(value: u64, round: fn(f64) -> (f64, usize)) -> (String, &'static str) {
    if value < 1_024 {
        return (value.to_string(), "B");
    }
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    let mut next = value as f64 / 1_024.;
    let mut unit = 0;
    let mut scaled = round(next);
    // The unit after rounding, so 1023.6 KB reads "1.00 MB", not "1024 KB".
    while scaled.0 >= 1_024. && unit < UNITS.len() - 1 {
        next /= 1_024.;
        unit += 1;
        scaled = round(next);
    }
    let (rounded, digits) = scaled;
    (format!("{rounded:.digits$}"), UNITS[unit])
}

/// t3code's `formatBytes`: "839 GB", "24.7 GB", "1.50 TB".
pub(super) fn format_bytes(value: u64) -> String {
    let (number, unit) = scale_bytes(value, round_scaled);
    format!("{number} {unit}")
}

/// What's used of a total, "6.92 GB / 8.00 GB", or shorter where the panel stopped growing
/// with the text (`design/next-ideas`, topic 13 C): without the spaces and the repeated unit,
/// "6.9/8 GB".
pub(super) fn format_bytes_of(used: u64, total: u64, short: bool) -> String {
    if !short {
        return format!("{} / {}", format_bytes(used), format_bytes(total));
    }
    let (used, used_unit) = scale_bytes(used, round_short);
    let (total, total_unit) = scale_bytes(total, round_short);
    if used_unit == total_unit {
        format!("{used}/{total} {total_unit}")
    } else {
        format!("{used} {used_unit}/{total} {total_unit}")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct DiskEntry {
    pub(super) display_name: String,
    pub(super) free_bytes: u64,
    pub(super) used_bytes: u64,
    pub(super) total_bytes: u64,
    pub(super) used_percent: u32,
    pub(super) is_agentz_storage: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Space {
    pub(super) free_bytes: u64,
    pub(super) used_bytes: u64,
    pub(super) total_bytes: u64,
    pub(super) used_percent: u32,
}

/// Where the gauge's numbers come from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum PrimarySource {
    /// The disk agentZ's data folder is on.
    Agentz,
    /// Every disk's together, when that disk couldn't be read.
    Disks,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct StorageSummary {
    pub(super) primary: Space,
    pub(super) primary_source: PrimarySource,
    /// agentZ's disk first.
    pub(super) disks: Vec<DiskEntry>,
    pub(super) total_all_bytes: u64,
    pub(super) free_all_bytes: u64,
    pub(super) used_all_bytes: u64,
    pub(super) all_used_percent: u32,
}

fn space(free: u64, total: u64) -> Space {
    let free_bytes = free.min(total);
    let used_bytes = total - free_bytes;
    Space {
        free_bytes,
        used_bytes,
        total_bytes: total,
        used_percent: percent_used(used_bytes, total),
    }
}

/// t3code's `summarizeHostStorage`; `None` when no disk could be read.
pub(super) fn summarize_storage(load: &MachineLoad) -> Option<StorageSummary> {
    let disks: Vec<DiskEntry> = load
        .disks
        .iter()
        .filter(|disk| disk.total_bytes > 0)
        .map(|disk| {
            let space = space(disk.free_bytes, disk.total_bytes);
            DiskEntry {
                display_name: disk.label.clone().unwrap_or_else(|| disk.mount.clone()),
                free_bytes: space.free_bytes,
                used_bytes: space.used_bytes,
                total_bytes: space.total_bytes,
                used_percent: space.used_percent,
                is_agentz_storage: disk.is_agentz_storage,
            }
        })
        .collect();
    let total_all_bytes: u64 = disks.iter().map(|disk| disk.total_bytes).sum();
    let free_all_bytes: u64 = disks.iter().map(|disk| disk.free_bytes).sum();
    let used_all_bytes = total_all_bytes.saturating_sub(free_all_bytes);
    let all_used_percent = percent_used(used_all_bytes, total_all_bytes);
    let (primary, primary_source) = match (load.disk_free_bytes, load.disk_total_bytes) {
        (Some(free), Some(total)) if total > 0 => (space(free, total), PrimarySource::Agentz),
        _ if !disks.is_empty() && total_all_bytes > 0 => {
            (space(free_all_bytes, total_all_bytes), PrimarySource::Disks)
        }
        _ => return None,
    };
    Some(StorageSummary {
        primary,
        primary_source,
        disks,
        total_all_bytes,
        free_all_bytes,
        used_all_bytes,
        all_used_percent,
    })
}

impl StorageSummary {
    /// Whether the tooltip lists the disks: several, or one that isn't the gauge's.
    pub(super) fn single_disk_matches_gauge(&self) -> bool {
        match self.disks.as_slice() {
            [disk] => {
                self.primary_source == PrimarySource::Disks
                    || (disk.total_bytes == self.primary.total_bytes
                        && disk.free_bytes == self.primary.free_bytes)
            }
            _ => false,
        }
    }

    pub(super) fn shows_disk_breakdown(&self) -> bool {
        self.disks.len() > 1 || (self.disks.len() == 1 && !self.single_disk_matches_gauge())
    }

    /// The tooltip's headline and the line under it.
    pub(super) fn summary_lines(&self) -> (String, String) {
        let disk_count = self.disks.len();
        if disk_count > 1 {
            (
                format!(
                    "{} free across {disk_count} disks",
                    format_bytes(self.free_all_bytes)
                ),
                format!(
                    "{} / {} used ({}%)",
                    format_bytes(self.used_all_bytes),
                    format_bytes(self.total_all_bytes),
                    self.all_used_percent
                ),
            )
        } else if self.single_disk_matches_gauge() {
            (
                format!(
                    "{} free of {}",
                    format_bytes(self.free_all_bytes),
                    format_bytes(self.total_all_bytes)
                ),
                format!(
                    "{}% used · 1 disk · {}",
                    self.all_used_percent, self.disks[0].display_name
                ),
            )
        } else {
            (
                format!(
                    "{} free of {}",
                    format_bytes(self.primary.free_bytes),
                    format_bytes(self.primary.total_bytes)
                ),
                format!("{}% used", self.primary.used_percent),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use agentz_protocol::machine_load::MachineDisk;

    use super::*;

    const GB: u64 = 1 << 30;

    fn disk(mount: &str, free: u64, total: u64, is_agentz_storage: bool) -> MachineDisk {
        MachineDisk {
            mount: mount.into(),
            label: None,
            free_bytes: free,
            total_bytes: total,
            is_agentz_storage,
        }
    }

    #[test]
    fn bytes_read_as_t3codes() {
        assert_eq!(format_bytes(512), "512 B");
        assert_eq!(format_bytes(1_536), "1.50 KB");
        assert_eq!(format_bytes(24_700 * 1_024 * 1_024 + GB / 40), "24.1 GB");
        assert_eq!(format_bytes(839 * GB), "839 GB");
        assert_eq!(format_bytes(1_536 * GB), "1.50 TB");
        // Rounded before the unit is picked.
        assert_eq!(format_bytes(1_048_167), "1.00 MB");
    }

    #[test]
    fn shorter_values_drop_spaces_and_repeated_units() {
        let memory = (6.92 * GB as f64) as u64;
        assert_eq!(format_bytes_of(memory, 8 * GB, false), "6.92 GB / 8.00 GB");
        assert_eq!(format_bytes_of(memory, 8 * GB, true), "6.9/8 GB");
        assert_eq!(format_bytes_of(191 * GB, 228 * GB, true), "191/228 GB");
        assert_eq!(format_bytes_of(839 * GB, 1_536 * GB, true), "839 GB/1.5 TB");
    }

    #[test]
    fn the_gauge_is_agentzs_disk_and_lists_the_others() {
        let load = MachineLoad {
            disk_free_bytes: Some(400 * GB),
            disk_total_bytes: Some(1_000 * GB),
            disks: vec![
                disk("/", 400 * GB, 1_000 * GB, true),
                disk("/Volumes/Backup", 100 * GB, 500 * GB, false),
            ],
            ..MachineLoad::default()
        };
        let summary = summarize_storage(&load).expect("disks");
        assert_eq!(summary.primary_source, PrimarySource::Agentz);
        assert_eq!(summary.primary.used_bytes, 600 * GB);
        assert_eq!(summary.primary.used_percent, 60);
        assert!(summary.shows_disk_breakdown());
        assert_eq!(
            summary.summary_lines(),
            (
                "500 GB free across 2 disks".to_string(),
                "1000 GB / 1.46 TB used (67%)".to_string()
            )
        );
    }

    #[test]
    fn one_disk_like_the_gauge_needs_no_list() {
        let load = MachineLoad {
            disk_free_bytes: Some(400 * GB),
            disk_total_bytes: Some(1_000 * GB),
            disks: vec![disk("/", 400 * GB, 1_000 * GB, true)],
            ..MachineLoad::default()
        };
        let summary = summarize_storage(&load).expect("a disk");
        assert!(!summary.shows_disk_breakdown());
        assert_eq!(summary.summary_lines().1, "60% used · 1 disk · /");
    }

    #[test]
    fn without_agentzs_disk_the_gauge_is_every_disk() {
        let load = MachineLoad {
            disks: vec![disk("/", 10 * GB, 100 * GB, false)],
            ..MachineLoad::default()
        };
        let summary = summarize_storage(&load).expect("a disk");
        assert_eq!(summary.primary_source, PrimarySource::Disks);
        assert_eq!(summary.primary.used_percent, 90);
        assert!(summarize_storage(&MachineLoad::default()).is_none());
    }
}
