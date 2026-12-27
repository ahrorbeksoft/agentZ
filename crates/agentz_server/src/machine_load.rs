//! Reads how loaded the machine is (t3code's `HostResources`): CPU and memory through
//! `sysinfo` (on macOS the memory in use from the kernel, [`memory`]), the room on agentZ's
//! disk and the machine's other local disks, and the pressure on each from Linux PSI and
//! macOS's memory pressure level. The server samples it every 5 seconds while a client
//! subscribes (`server::machine_load_requests`).

mod disks;
mod memory;
mod pressure;

use std::path::{Path, PathBuf};
use std::time::Duration;

use agentz_protocol::machine_load::{MachineDisk, MachineLoad};
use sysinfo::{MemoryRefreshKind, System};

use disks::{DiscoveredMount, MAX_REPORTED_DISKS, sort_disks};
use pressure::{PressureGrader, PressureSample};

/// t3code's `PRESSURE_INTERVAL` and its cache's time to live.
pub(crate) const SAMPLE_INTERVAL: Duration = Duration::from_secs(5);

pub(crate) struct Sampler {
    system: System,
    /// agentZ's data folder, where its worktrees and pastures are, with links resolved.
    storage_dir: PathBuf,
    grader: PressureGrader,
    /// Whether the CPUs were read before: their use is measured between two reads.
    read_cpus: bool,
}

impl Sampler {
    pub(crate) fn new(data_dir: &Path) -> Self {
        Self {
            system: System::new(),
            storage_dir: dunce::canonicalize(data_dir).unwrap_or_else(|_| data_dir.into()),
            grader: PressureGrader::default(),
            read_cpus: false,
        }
    }

    /// Blocks for a moment the first time, to measure the CPUs' use.
    pub(crate) fn sample(&mut self) -> MachineLoad {
        self.system.refresh_cpu_usage();
        if !self.read_cpus {
            std::thread::sleep(sysinfo::MINIMUM_CPU_UPDATE_INTERVAL);
            self.system.refresh_cpu_usage();
            self.read_cpus = true;
        }
        let cpu_count = self.system.cpus().len() as u32;
        let cpu_utilization =
            (cpu_count > 0).then(|| (self.system.global_cpu_usage() / 100.).clamp(0., 1.));
        self.system
            .refresh_memory_specifics(MemoryRefreshKind::new().with_ram());
        let total_memory_bytes = self.system.total_memory();
        let available_memory_bytes = memory::used_bytes()
            .map_or_else(
                || self.system.available_memory(),
                |used| total_memory_bytes.saturating_sub(used),
            )
            .min(total_memory_bytes);

        let gauge = disk_space(&self.storage_dir);
        let mut disks: Vec<MachineDisk> = local_disks(&self.storage_dir)
            .into_iter()
            .filter(|(_, (_, total))| *total > 0)
            .map(|(mount, (free, total))| MachineDisk {
                mount: mount.mount,
                label: mount.label,
                free_bytes: free.min(total),
                total_bytes: total,
                is_agentz_storage: mount.is_agentz_storage,
            })
            .collect();
        sort_disks(&mut disks);
        disks.truncate(MAX_REPORTED_DISKS);

        let pressure = self.grader.grade(&PressureSample {
            cpu_idle: cpu_utilization.map(|used| 1. - f64::from(used)),
            disk_free_bytes: gauge.map(|(free, _)| free),
            disk_total_bytes: gauge.map(|(_, total)| total),
            ..pressure_readings()
        });
        MachineLoad {
            cpu_utilization,
            cpu_count,
            available_memory_bytes,
            total_memory_bytes,
            disk_free_bytes: gauge.map(|(free, _)| free),
            disk_total_bytes: gauge.map(|(_, total)| total),
            disks,
            pressure,
        }
    }
}

/// The free and total bytes of the disk `path` is on.
#[cfg(target_os = "linux")]
// statvfs's fields are u64 on some libcs and targets, and narrower on others.
#[allow(clippy::useless_conversion)]
fn disk_space(path: &Path) -> Option<(u64, u64)> {
    let stats = nix::sys::statvfs::statvfs(path).ok()?;
    let unit = u64::from(stats.fragment_size());
    let total = u64::from(stats.blocks()).saturating_mul(unit);
    let free = u64::from(stats.blocks_available()).saturating_mul(unit);
    (total > 0).then_some((free.min(total), total))
}

#[cfg(target_os = "macos")]
fn disk_space(path: &Path) -> Option<(u64, u64)> {
    let stats = nix::sys::statfs::statfs(path).ok()?;
    let unit = u64::from(stats.block_size());
    let total = stats.blocks().saturating_mul(unit);
    let free = stats.blocks_available().saturating_mul(unit);
    (total > 0).then_some((free.min(total), total))
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn disk_space(_: &Path) -> Option<(u64, u64)> {
    None
}

#[cfg(target_os = "linux")]
fn local_disks(storage_dir: &Path) -> Vec<(DiscoveredMount, (u64, u64))> {
    // Read fresh each time, so an unmounted drive disappears at once.
    let Ok(mount_info) = std::fs::read_to_string("/proc/self/mountinfo") else {
        return Vec::new();
    };
    disks::linux_mounts(&mount_info, storage_dir)
        .into_iter()
        .filter_map(|mount| {
            let space = disk_space(Path::new(&mount.mount))?;
            Some((mount, space))
        })
        .collect()
}

/// `getfsstat` with `MNT_NOWAIT` gives each file system's numbers as last known, so a hung
/// network mount can't hold the sample.
#[cfg(target_os = "macos")]
fn local_disks(storage_dir: &Path) -> Vec<(DiscoveredMount, (u64, u64))> {
    use std::ffi::CStr;

    // SAFETY: a null buffer only asks for the count.
    let count = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    let Ok(count) = usize::try_from(count) else {
        return Vec::new();
    };
    // Room for file systems mounted meanwhile.
    let mut buffer: Vec<libc::statfs> = Vec::with_capacity(count + 8);
    let size = buffer.capacity() * std::mem::size_of::<libc::statfs>();
    // SAFETY: the buffer has room for `size` bytes of `statfs`, and `getfsstat` writes at most
    // that and says how many it wrote.
    let written = unsafe {
        libc::getfsstat(
            buffer.as_mut_ptr(),
            libc::c_int::try_from(size).unwrap_or(libc::c_int::MAX),
            libc::MNT_NOWAIT,
        )
    };
    let Ok(written) = usize::try_from(written) else {
        return Vec::new();
    };
    // SAFETY: `getfsstat` initialized the first `written` entries.
    unsafe { buffer.set_len(written.min(buffer.capacity())) };
    let text = |field: &[libc::c_char]| {
        // SAFETY: the kernel NUL-terminates each of `statfs`'s names.
        unsafe { CStr::from_ptr(field.as_ptr()) }
            .to_string_lossy()
            .into_owned()
    };
    let mut space = std::collections::HashMap::new();
    let mounts: Vec<disks::DarwinMount> = buffer
        .iter()
        .map(|stats| {
            let flags = stats.f_flags;
            let mount = text(&stats.f_mntonname);
            let unit = u64::from(stats.f_bsize);
            space.insert(
                mount.clone(),
                (
                    stats.f_bavail.saturating_mul(unit),
                    stats.f_blocks.saturating_mul(unit),
                ),
            );
            disks::DarwinMount {
                device: text(&stats.f_mntfromname),
                mount,
                fs_type: text(&stats.f_fstypename),
                local: flags & libc::MNT_LOCAL as u32 != 0,
                browsable: flags & libc::MNT_DONTBROWSE as u32 == 0,
                read_only: flags & libc::MNT_RDONLY as u32 != 0,
            }
        })
        .collect();
    disks::darwin_mounts(&mounts, storage_dir)
        .into_iter()
        .filter_map(|mount| {
            let space = *space.get(&mount.mount)?;
            Some((mount, space))
        })
        .collect()
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn local_disks(_: &Path) -> Vec<(DiscoveredMount, (u64, u64))> {
    Vec::new()
}

/// Linux's pressure stall information for memory, CPU and storage.
#[cfg(target_os = "linux")]
fn pressure_readings() -> PressureSample {
    let read = |kind: &str| std::fs::read_to_string(format!("/proc/pressure/{kind}")).ok();
    let memory = read("memory").unwrap_or_default();
    let cpu = read("cpu").unwrap_or_default();
    let io = read("io").unwrap_or_default();
    PressureSample {
        memory_some: pressure::psi_average(&memory, "some", "avg10"),
        memory_full: pressure::psi_average(&memory, "full", "avg10"),
        cpu_some: pressure::psi_average(&cpu, "some", "avg60"),
        io_full: pressure::psi_average(&io, "full", "avg60"),
        ..PressureSample::default()
    }
}

/// macOS's memory pressure level, read in the server's own process: under pressure a new
/// `sysctl` process may never start.
#[cfg(target_os = "macos")]
fn pressure_readings() -> PressureSample {
    let mut level: libc::c_int = 0;
    let mut size = std::mem::size_of::<libc::c_int>();
    // SAFETY: the name is NUL-terminated, and `level` has the `size` the value takes.
    let result = unsafe {
        libc::sysctlbyname(
            c"kern.memorystatus_vm_pressure_level".as_ptr(),
            (&raw mut level).cast(),
            &mut size,
            std::ptr::null_mut(),
            0,
        )
    };
    PressureSample {
        darwin_memory_level: (result == 0).then_some(level),
        ..PressureSample::default()
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn pressure_readings() -> PressureSample {
    PressureSample::default()
}
