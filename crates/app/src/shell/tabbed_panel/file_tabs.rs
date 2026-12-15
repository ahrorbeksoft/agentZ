//! Files as tabs of the panel (`design/panels`, topics 6 E and 15): a file picked in the
//! explorer or a link to one opens in a viewer there, kept while its tab is in the active
//! thread's panel, and the lines a viewer sends go to that thread's composer.

use std::path::Path;

use gpui::{AppContext as _, Context, Entity, Window};

use super::super::Shell;
use crate::file_viewer::{FileViewer, FileViewerEvent};
use crate::machines::{MachineId, ThreadKey};
use crate::tabbed_panel::{PanelTab, PanelTabs};

impl Shell {
    /// Opens a file as a tab beside the active thread, at `line` (from 1). A phone has no
    /// panel: the file opens as it did before, with the system.
    pub(in crate::shell) fn open_file_in_panel(
        &mut self,
        machine: MachineId,
        path: &Path,
        line: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.panel_thread().is_none() || crate::responsive::has_phone_chrome(window) {
            crate::machine_files::open_and_log(machine, path, cx);
            return;
        }
        let tab = PanelTab::file(machine, path);
        let was_open = self.panel_files.contains_key(&tab);
        self.open_in_panel(tab.clone(), window, cx);
        if let Some(viewer) = self.file_viewer(&tab, window, cx) {
            viewer.update(cx, |viewer, cx| {
                // Opened again, it shows the file as it is now.
                if was_open {
                    viewer.reload(cx);
                }
                if let Some(line) = line {
                    viewer.go_to_line(line as usize, cx);
                }
            });
        }
    }

    /// The viewer of a file tab, made the first time it's asked for.
    pub(super) fn file_viewer(
        &mut self,
        tab: &PanelTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<FileViewer>> {
        if let Some((viewer, _)) = self.panel_files.get(tab) {
            return Some(viewer.clone());
        }
        let (machine, path) = tab.file_place()?;
        let client = self.machines.read(cx).client(machine, cx)?;
        // The host's turns end with what its agent wrote, which the viewer reads again.
        let thread = self
            .panel_thread()
            .filter(|host| host.machine == machine)
            .map(|host| host.thread);
        let viewer = cx.new(|cx| FileViewer::new(client, thread, path, cx));
        let subscription = cx.subscribe_in(
            &viewer,
            window,
            |this, _, event: &FileViewerEvent, window, cx| match event {
                FileViewerEvent::AddToPrompt { path, lines, text } => {
                    if let Some(view) = this.active_agent_view() {
                        view.update(cx, |view, cx| {
                            view.mention_lines(path, lines.clone(), text, window, cx)
                        });
                    }
                }
            },
        );
        self.panel_files
            .insert(tab.clone(), (viewer.clone(), subscription));
        Some(viewer)
    }

    /// Keeps the viewers of the file tabs in the active thread's open panel.
    pub(super) fn sync_panel_files(&mut self, open: Option<&(ThreadKey, PanelTabs)>) -> bool {
        let before = self.panel_files.len();
        match open {
            Some((_, tabs)) => {
                let wanted: Vec<&PanelTab> = tabs
                    .tabs()
                    .map(|(_, tab)| tab)
                    .filter(|tab| matches!(tab, PanelTab::File { .. }))
                    .collect();
                self.panel_files.retain(|tab, _| wanted.contains(&tab));
            }
            None => self.panel_files.clear(),
        }
        self.panel_files.len() < before
    }
}
