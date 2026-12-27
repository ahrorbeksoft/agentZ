//! How loaded a machine is, for the thread panel's Machine load rows (t3code's
//! `HostResourcesSnapshot` and `HostPressure`): its CPU, memory and disks, and whether work
//! there stalls. The server reads it every few seconds while a client subscribes
//! ([`crate::Request::SubscribeMachineLoad`]).

use serde::{Deserialize, Serialize};

/// How much a resource holds work back (t3code's `HostPressureLevel`).
#[derive(
    Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize,
)]
pub enum PressureLevel {
    #[default]
    None,
    Elevated,
    Severe,
}

/// The pressure on each resource, graded with hysteresis across samples.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachinePressure {
    pub memory: PressureLevel,
    pub cpu: PressureLevel,
    /// Every task waiting on storage (Linux PSI). The CPU row carries it, as t3code's does.
    pub io: PressureLevel,
    pub disk: PressureLevel,
}

/// A mounted local disk.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineDisk {
    pub mount: String,
    /// The volume's name, for one under `/Volumes`.
    pub label: Option<String>,
    pub free_bytes: u64,
    pub total_bytes: u64,
    /// The disk agentZ's data folder (its worktrees and pastures) is on.
    pub is_agentz_storage: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct MachineLoad {
    /// How busy the CPUs were since the last sample, from 0 to 1. `None` until there are two.
    pub cpu_utilization: Option<f32>,
    pub cpu_count: u32,
    /// What isn't in use: the files' cache counts as available, as the system gives it up
    /// when something needs the memory.
    pub available_memory_bytes: u64,
    pub total_memory_bytes: u64,
    /// The disk agentZ's data folder is on, the Disk row's gauge; `None` when it can't be read.
    pub disk_free_bytes: Option<u64>,
    pub disk_total_bytes: Option<u64>,
    /// The machine's local disks, agentZ's first.
    pub disks: Vec<MachineDisk>,
    pub pressure: MachinePressure,
}
