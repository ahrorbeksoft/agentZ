//! macOS's Screen Recording and Accessibility, as this Mac's server holds them: its terminals
//! and agents run every command an agent runs, so what they may do is decided by the grants
//! macOS attributes to the server's process tree (`design/composer-subthreads` topic 15).

use serde::{Deserialize, Serialize};

/// A macOS permission agents' commands need for UI work.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MacPermission {
    /// `screencapture` and other screenshots of windows and the screen.
    ScreenRecording,
    /// Clicking and typing in other apps.
    Accessibility,
}

/// Whether the server's commands have each permission.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MacPermissions {
    pub screen_recording: bool,
    pub accessibility: bool,
}

impl MacPermissions {
    pub fn granted(&self, permission: MacPermission) -> bool {
        match permission {
            MacPermission::ScreenRecording => self.screen_recording,
            MacPermission::Accessibility => self.accessibility,
        }
    }
}
