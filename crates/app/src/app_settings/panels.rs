//! How a thread's panel looks (`design/panels`, topics 1 and 2).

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
