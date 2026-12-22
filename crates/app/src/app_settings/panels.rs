//! How a thread's panels look and keep their widths (`design/panels`, topics 1, 2 and 5).

use serde::{Deserialize, Serialize};

/// The thread panel docked at the thread's right, or t3code's card over the conversation's top
/// right (Settings › Appearance › Thread panel, topic 2 A).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThreadPanelStyle {
    #[default]
    Docked,
    Card,
}

impl ThreadPanelStyle {
    pub const ALL: [Self; 2] = [Self::Docked, Self::Card];

    pub fn label(self) -> &'static str {
        match self {
            Self::Docked => "Docked",
            Self::Card => "Card",
        }
    }
}

/// Whose widths the thread panel and the tabbed panel keep (topic 5): each thread its own, by
/// default, or one width per panel for every thread. Either way they stay on this device.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PanelWidths {
    #[default]
    EachThread,
    Shared,
}

impl PanelWidths {
    pub const ALL: [Self; 2] = [Self::EachThread, Self::Shared];

    pub fn label(self) -> &'static str {
        match self {
            Self::EachThread => "Each thread's own",
            Self::Shared => "The same for every thread",
        }
    }
}
