//! The machine a server runs on, as its welcome names it, and the icon the app draws for it.

use serde::{Deserialize, Serialize};

/// The machine a server runs on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineInfo {
    /// Stable for the machine, whatever route reaches it (t3code's machine identity).
    pub id: String,
    pub hostname: String,
    pub os: String,
    pub arch: String,
}

/// What a machine is, drawn as its icon (t3code's `EnvironmentMachineKind`).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum MachineKind {
    Server,
    Cloud,
    Linux,
    Desktop,
    Laptop,
    MacMini,
    MacStudio,
    /// From a newer version.
    #[serde(untagged)]
    Unknown(serde_json::Value),
}

impl MachineKind {
    /// Every kind, in t3code's order.
    pub const ALL: [MachineKind; 7] = [
        MachineKind::Server,
        MachineKind::Cloud,
        MachineKind::Linux,
        MachineKind::Desktop,
        MachineKind::Laptop,
        MachineKind::MacMini,
        MachineKind::MacStudio,
    ];

    /// t3code's names for them.
    pub fn label(&self) -> &'static str {
        match self {
            MachineKind::Server | MachineKind::Unknown(_) => "Server",
            MachineKind::Cloud => "Cloud VM",
            MachineKind::Linux => "Linux/WSL",
            MachineKind::Desktop => "Desktop",
            MachineKind::Laptop => "Laptop",
            MachineKind::MacMini => "Mini PC",
            MachineKind::MacStudio => "Workstation",
        }
    }
}

/// A machine's icon: the kind its server detected, and the one chosen for it, if any.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MachineIcon {
    #[serde(default)]
    pub detected: Option<MachineKind>,
    #[serde(default)]
    pub chosen: Option<MachineKind>,
}

impl MachineIcon {
    /// The chosen kind, else the detected one, else a server (t3code's
    /// `resolveEnvironmentMachineKind`). A kind from a newer version counts as none.
    pub fn kind(&self) -> MachineKind {
        let known = |kind: &Option<MachineKind>| {
            kind.clone()
                .filter(|kind| !matches!(kind, MachineKind::Unknown(_)))
        };
        known(&self.chosen)
            .or_else(|| known(&self.detected))
            .unwrap_or(MachineKind::Server)
    }
}
