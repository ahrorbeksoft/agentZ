//! Files as tabs of the panel (`design/panels`, topics 6 E and 15): a file picked in the
//! explorer or a link to one opens in a viewer there, kept while its thread is open and has the
//! tab, so coming back finds it where it was, and the lines a viewer sends go to that thread's
//! composer. With the panel closed the one open has the thread's place (`full_place.rs`).

use std::path::{Path, PathBuf};

use gpui::{App, AppContext as _, Context, Entity, Subscription, Window};

use super::super::Shell;
use crate::file_viewer::{FileViewer, FileViewerEvent};
use crate::machines::{MachineId, ThreadKey};
use crate::panel_layouts::PanelLayouts;
use crate::tabbed_panel::PanelTab;

impl Shell {
    /// Opens a file as a tab beside the active thread, at `line` (from 1), or on a phone over
    /// the thread. With no thread open, with the system.
    pub(in crate::shell) fn open_file_in_panel(
        &mut self,
        machine: MachineId,
        path: &Path,
        line: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(host) = self.active_thread else {
            crate::machine_files::open_and_log(machine, path, cx);
            return;
        };
        if crate::responsive::has_phone_chrome(window) {
            return self.open_mobile_file(host, machine, path, line, window, cx);
        }
        let tab = PanelTab::file(machine, path);
        let was_open = self.panel_files.contains_key(&(host, tab.clone()));
        self.open_in_panel(tab.clone(), window, cx);
        if let Some(viewer) = self.file_viewer(&tab, window, cx) {
            viewer.update(cx, |viewer, cx| {
                // Opened again, it shows the file as it is now.
                if was_open {
                    viewer.show_own_file(cx);
                    viewer.reload(cx);
                }
                if let Some(line) = line {
                    viewer.go_to_line(line as usize, cx);
                }
            });
        }
    }

    /// The viewer of a file tab of the active thread's, made the first time it's asked for.
    pub(super) fn file_viewer(
        &mut self,
        tab: &PanelTab,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Entity<FileViewer>> {
        let place = (self.active_thread?, tab.clone());
        if let Some((viewer, _)) = self.panel_files.get(&place) {
            return Some(viewer.clone());
        }
        let (machine, path) = tab.file_place()?;
        let made = self.make_file_viewer(place.0, machine, path, window, cx)?;
        let viewer = made.0.clone();
        self.panel_files.insert(place, made);
        Some(viewer)
    }

    /// A viewer of a file for `host`, whose composer the lines it sends go to.
    pub(in crate::shell) fn make_file_viewer(
        &self,
        host: ThreadKey,
        machine: MachineId,
        path: PathBuf,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(Entity<FileViewer>, Subscription)> {
        let client = self.machines.read(cx).client(machine, cx)?;
        // The host's turns end with what its agent wrote, which the viewer reads again.
        let thread = (host.machine == machine).then_some(host.thread);
        let view = thread
            .and_then(|_| self.agent_view(host))
            .map(|view| view.downgrade());
        let viewer = cx.new(|cx| FileViewer::new(client, thread, path, view, cx));
        let subscription = cx.subscribe_in(
            &viewer,
            window,
            |this, _, event: &FileViewerEvent, window, cx| match event {
                FileViewerEvent::AddToPrompt { path, lines, text } => {
                    if let Some(view) = this.active_agent_view() {
                        this.uncover_mobile_thread(window, cx);
                        this.show_own_thread(cx);
                        view.update(cx, |view, cx| {
                            view.mention_lines(path, lines.clone(), text, window, cx)
                        });
                    }
                }
                // Its tab is named after the picture it shows.
                FileViewerEvent::ShownChanged => cx.notify(),
            },
        );
        Some((viewer, subscription))
    }

    /// The viewer of a file tab of the active thread's, once made.
    pub(in crate::shell) fn panel_file(&self, tab: &PanelTab) -> Option<&Entity<FileViewer>> {
        self.file_viewer_of(self.active_thread?, tab)
    }

    pub(in crate::shell) fn file_viewer_of(
        &self,
        host: ThreadKey,
        tab: &PanelTab,
    ) -> Option<&Entity<FileViewer>> {
        self.panel_files
            .get(&(host, tab.clone()))
            .map(|(viewer, _)| viewer)
    }

    /// Drops the viewers whose tab closed or whose thread isn't open anymore. Returns whether
    /// one of the active thread's went.
    pub(super) fn sync_panel_files(&mut self, cx: &App) -> bool {
        let active = self.active_thread;
        let (open_threads, panel_views) = (&self.open_threads, &self.panel_views);
        let mut dropped_active = false;
        self.panel_files.retain(|(host, tab), _| {
            let is_kept = (open_threads.contains_key(host) || panel_views.contains_key(host))
                && (PanelLayouts::tabs(*host, cx).find(tab).is_some()
                    || self.full_place.draws(*host, tab));
            dropped_active |= !is_kept && active == Some(*host);
            is_kept
        });
        dropped_active
    }

    /// Tells the viewers which of them the active thread's panel draws.
    pub(super) fn show_panel_files(&self, shown: &[PanelTab], cx: &mut Context<Self>) {
        let active = self.active_thread;
        let is_in_place = self.opens_in_place(cx);
        let has_composer = self
            .active_agent_view()
            .is_some_and(|view| view.read(cx).has_composer(cx));
        for ((host, tab), (viewer, _)) in &self.panel_files {
            let is_shown = active == Some(*host) && shown.contains(tab);
            viewer.update(cx, |viewer, cx| {
                viewer.set_shown(is_shown, cx);
                viewer.set_in_place(is_in_place, cx);
                viewer.set_has_composer(has_composer);
            });
        }
    }
}
