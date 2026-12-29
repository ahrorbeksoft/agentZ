//! What the Disk row shows (t3code's `ThreadDetailsMachineLoad.logic.ts`): the gauge's disk
//! and every local disk.

use agentz_protocol::machine_load::MachineLoad;

use crate::sizes::format_size;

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

    /// Whether the tooltip lists the disks: several, or one that isn't the gauge's.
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
                    format_size(self.free_all_bytes)
                ),
                format!(
                    "{} / {} used ({}%)",
                    format_size(self.used_all_bytes),
                    format_size(self.total_all_bytes),
                    self.all_used_percent
                ),
            )
        } else if self.single_disk_matches_gauge() {
            (
                format!(
                    "{} free of {}",
                    format_size(self.free_all_bytes),
                    format_size(self.total_all_bytes)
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
                    format_size(self.primary.free_bytes),
                    format_size(self.primary.total_bytes)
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
                "1000 GB / 1.5 TB used (67%)".to_string()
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
