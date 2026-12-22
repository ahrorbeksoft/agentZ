//! How the main area is laid out (`design/small-and-wide`, topic 12): one switch in the title
//! bar with three modes. **Full Screen**: whatever is opened takes the thread's place
//! (`shell/full_place.rs`). **Side**: it opens beside the thread, in the tabbed panel
//! (`shell/tabbed_panel.rs`). **Workspace**: panes, which today's Workspaces view shows
//! (`spaces_view.rs`). The mode is kept on this device by `panel_layouts`, and the shell goes
//! from one to another (`shell/modes.rs`).

use gpui::{Action, App, KeyBinding, actions};
use serde::{Deserialize, Serialize};
use ui::prelude::*;

use crate::shell;

actions!(
    layout,
    [
        /// Opens files, changes, terminals and subthreads in the thread's place.
        FullScreen,
        /// Opens them in the panel beside the thread.
        Side,
        /// Shows the workspaces and their panes.
        Workspace,
    ]
);

/// What has the thread's place in Full Screen: Escape there goes back to the thread, unless a
/// terminal, a search or a menu in it takes the key.
pub const FULL_PLACE_KEY_CONTEXT: &str = "FullPlace";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayoutMode {
    FullScreen,
    /// Where a new install starts.
    #[default]
    Side,
    Workspace,
}

impl LayoutMode {
    /// As the switch has them.
    pub const ALL: [Self; 3] = [Self::FullScreen, Self::Side, Self::Workspace];

    pub fn label(self) -> &'static str {
        match self {
            Self::FullScreen => "Full Screen",
            Self::Side => "Side",
            Self::Workspace => "Workspace",
        }
    }

    pub fn icon(self) -> IconName {
        match self {
            Self::FullScreen => IconName::LayoutFullScreen,
            Self::Side => IconName::LayoutSide,
            Self::Workspace => IconName::LayoutWorkspace,
        }
    }

    pub fn action(self) -> Box<dyn Action> {
        match self {
            Self::FullScreen => Box::new(FullScreen),
            Self::Side => Box::new(Side),
            Self::Workspace => Box::new(Workspace),
        }
    }

    /// Whether the mode shows the Threads view: a thread, and what opens in its place or
    /// beside it.
    pub fn shows_threads(self) -> bool {
        self != Self::Workspace
    }
}

/// ⌘⌥1, ⌘⌥2 and ⌘⌥3, Ctrl+Alt on Linux and Windows. ⌥ with a digit alone types a character on
/// many keyboards: @, # or €.
pub fn bind_keys(cx: &mut App) {
    let context = Some(shell::KEY_CONTEXT);
    #[cfg(target_os = "macos")]
    cx.bind_keys([
        KeyBinding::new("cmd-alt-1", FullScreen, context),
        KeyBinding::new("cmd-alt-2", Side, context),
        KeyBinding::new("cmd-alt-3", Workspace, context),
    ]);
    #[cfg(not(target_os = "macos"))]
    cx.bind_keys([
        KeyBinding::new("ctrl-alt-1", FullScreen, context),
        KeyBinding::new("ctrl-alt-2", Side, context),
        KeyBinding::new("ctrl-alt-3", Workspace, context),
    ]);
    cx.bind_keys([KeyBinding::new(
        "escape",
        menu::Cancel,
        Some(FULL_PLACE_KEY_CONTEXT),
    )]);
}
