//! What fills a phone's page over its thread (`design/phone`): a file, the changes or the
//! terminals, one at a time, each under the thread's own header with Back to what it was opened
//! from; and where Back leads from a thread: the thread it belongs to, else the list.

use std::path::Path;

use gpui::{App, Context, Entity, Subscription, Window};

use super::Shell;
use crate::agent_view::AgentView;
use crate::diff_panel::DiffPanel;
use crate::file_viewer::FileViewer;
use crate::machines::{MachineId, ThreadKey};
use crate::tabbed_panel::PanelTab;

/// How many threads up Back goes at most, should two ever name each other as parents.
const MAX_ANCESTORS: usize = 8;

/// A file opened over a phone's thread.
pub(super) struct PhoneFile {
    host: ThreadKey,
    pub(super) viewer: Entity<FileViewer>,
    /// Whether it was picked in the thread's files, which closing it goes back to.
    is_from_files: bool,
    _events: Subscription,
}

/// What covers a phone's thread.
pub(super) enum MobileLayer {
    File(Entity<FileViewer>),
    Changes(Entity<DiffPanel>),
    Terminals(Entity<AgentView>),
}

impl Shell {
    /// What's in front of the open thread, if anything.
    pub(super) fn mobile_layer(&self, cx: &App) -> Option<MobileLayer> {
        self.mobile_file()
            .map(|file| MobileLayer::File(file.viewer.clone()))
            .or_else(|| self.mobile_layer_under_file(cx))
    }

    /// What shows once the file is closed: a file opened from the changes goes back to them.
    pub(super) fn mobile_layer_under_file(&self, cx: &App) -> Option<MobileLayer> {
        if let Some(changes) = self.mobile_changes(cx) {
            return Some(MobileLayer::Changes(changes));
        }
        self.active_agent_view()
            .filter(|view| view.read(cx).shows_phone_terminals())
            .map(MobileLayer::Terminals)
    }

    pub(super) fn mobile_file(&self) -> Option<&PhoneFile> {
        self.phone_file
            .as_ref()
            .filter(|file| self.active_thread == Some(file.host))
    }

    /// The changes over the thread.
    pub(super) fn mobile_changes(&self, cx: &App) -> Option<Entity<DiffPanel>> {
        self.diff_panel.clone().filter(|_| {
            self.shown_panel(cx)
                .is_some_and(|(_, tabs)| tabs.shows(&PanelTab::Changes))
        })
    }

    /// Shows a file over the open thread, at `line` (from 1).
    pub(super) fn open_mobile_file(
        &mut self,
        host: ThreadKey,
        machine: MachineId,
        path: &Path,
        line: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some((viewer, events)) =
            self.make_file_viewer(host, machine, path.to_path_buf(), window, cx)
        else {
            return;
        };
        viewer.update(cx, |viewer, cx| {
            // The page's header has its name and its buttons.
            viewer.set_in_place(true, cx);
            viewer.set_shown(true, cx);
            if let Some(line) = line {
                viewer.go_to_line(line as usize, cx);
            }
        });
        // Another file opened from this one keeps the way back to where the first was picked.
        let is_from_files = self.mobile_file().is_some_and(|file| file.is_from_files)
            || self
                .active_agent_view()
                .is_some_and(|view| view.read(cx).shows_phone_files());
        self.close_phone_sheet(cx);
        window.dismiss_virtual_keyboard();
        self.phone_file = Some(PhoneFile {
            host,
            viewer,
            is_from_files,
            _events: events,
        });
        cx.notify();
    }

    pub(super) fn close_mobile_file(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(file) = self.phone_file.take() {
            self.focus_main(window, cx);
            if file.is_from_files
                && self.active_thread == Some(file.host)
                && let Some(view) = self.active_agent_view()
            {
                view.update(cx, |view, cx| view.return_to_phone_files(window, cx));
            }
            cx.notify();
        }
    }

    /// Whether a message is being written in the open thread, over the keyboard.
    pub(super) fn is_mobile_typing(&self, cx: &App) -> bool {
        self.active_agent_view()
            .is_some_and(|view| view.read(cx).is_phone_composer_open())
    }

    /// Closes the open thread's sheet, for what was picked in it to show.
    pub(super) fn close_phone_sheet(&mut self, cx: &mut Context<Self>) {
        if let Some(view) = self
            .active_agent_view()
            .filter(|view| view.read(cx).has_phone_sheet())
        {
            view.update(cx, |view, cx| view.close_phone_sheet(cx));
        }
    }

    /// Closes whatever covers the phone's thread, for what goes on in its conversation.
    pub(super) fn uncover_mobile_thread(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_mobile_file(window, cx);
        if self.is_phone && self.mobile_changes(cx).is_some() {
            self.toggle_diff(&crate::ToggleDiff, window, cx);
        }
    }

    /// The thread the open one belongs to, which Back leads to.
    pub(super) fn mobile_parent(&self, cx: &App) -> Option<ThreadKey> {
        self.parent_thread(self.active_thread?, cx)
    }

    /// The threads Back goes through from the open one, the nearest first.
    pub(super) fn mobile_ancestors(&self, cx: &App) -> Vec<ThreadKey> {
        let mut ancestors: Vec<ThreadKey> = Vec::new();
        let mut thread = self.active_thread;
        while let Some(parent) = thread.and_then(|thread| self.parent_thread(thread, cx)) {
            if ancestors.len() == MAX_ANCESTORS
                || self.active_thread == Some(parent)
                || ancestors.contains(&parent)
            {
                break;
            }
            ancestors.push(parent);
            thread = Some(parent);
        }
        ancestors
    }

    fn parent_thread(&self, key: ThreadKey, cx: &App) -> Option<ThreadKey> {
        let thread = self.thread(key, cx)?;
        let parent = match thread.parent() {
            Some(parent) => ThreadKey {
                machine: key.machine,
                thread: parent,
            },
            None => {
                let parent = thread.remote_parent()?;
                self.machines.read(cx).remote_thread(&parent, cx)?
            }
        };
        self.thread(parent, cx).is_some().then_some(parent)
    }

    /// Back, by the header's button, the edge swipe or the browser: closes what's over the
    /// thread, then goes from a subthread to its thread, and from there to the list.
    pub(super) fn mobile_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.mobile_layer(cx) {
            Some(MobileLayer::File(_)) => self.close_mobile_file(window, cx),
            Some(MobileLayer::Changes(_)) => self.toggle_diff(&crate::ToggleDiff, window, cx),
            Some(MobileLayer::Terminals(view)) => {
                view.update(cx, |view, cx| view.toggle_terminal_drawer(window, cx));
                cx.notify();
            }
            None => match self.mobile_ancestors(cx).first() {
                Some(parent) => self.open_thread(*parent, window, cx),
                None => self.mobile_go_back(window, cx),
            },
        }
    }
}
