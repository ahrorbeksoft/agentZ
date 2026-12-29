//! The keys of the side panel's tabs (`design/december-29`, topic 8): Zed's, for the focused
//! group's. They're the panel's own, so elsewhere they do what they did. On Linux and Windows
//! a shell has the plain ones, and in a terminal they take Shift too. A browser keeps its own
//! Ctrl-W and Ctrl-PageUp: the web app has none of these.

use gpui::{App, Context, KeyBinding, Window};

use super::super::Shell;
use crate::tabbed_panel::PanelTab;
use crate::{CloseTab, NextTab, PreviousTab, ToggleFullScreen};

pub const KEY_CONTEXT: &str = "SidePanel";
const OUTSIDE_TERMINALS: &str = "SidePanel && !Terminal";

pub fn init(cx: &mut App) {
    let panel = Some(KEY_CONTEXT);
    let is_web = cfg!(target_family = "wasm");
    if !is_web && cx.platform_info().is_mac() {
        cx.bind_keys([
            KeyBinding::new("cmd-w", CloseTab, panel),
            KeyBinding::new("cmd-}", NextTab, panel),
            KeyBinding::new("cmd-{", PreviousTab, panel),
        ]);
    } else if !is_web {
        cx.bind_keys([
            KeyBinding::new("ctrl-shift-w", CloseTab, panel),
            KeyBinding::new("ctrl-shift-pagedown", NextTab, panel),
            KeyBinding::new("ctrl-shift-pageup", PreviousTab, panel),
            // Bound last, so menus and the shortcut sheet name these wherever they work.
            KeyBinding::new("ctrl-w", CloseTab, Some(OUTSIDE_TERMINALS)),
            KeyBinding::new("ctrl-pagedown", NextTab, Some(OUTSIDE_TERMINALS)),
            KeyBinding::new("ctrl-pageup", PreviousTab, Some(OUTSIDE_TERMINALS)),
        ]);
    }
    cx.bind_keys([KeyBinding::new("shift-escape", ToggleFullScreen, panel)]);
}

impl Shell {
    /// The thread's own tab doesn't close: the key goes on to what else has it.
    pub(super) fn close_tab(&mut self, _: &CloseTab, _: &mut Window, cx: &mut Context<Self>) {
        let selected = self.side_panel(cx).and_then(|(_, tabs)| {
            let group = tabs.focused();
            let index = tabs.selected(group)?;
            (tabs.selected_tab(group) != Some(&PanelTab::Own)).then_some((group, index))
        });
        match selected {
            Some((group, index)) => self.close_panel_tab(group, index, cx),
            None => cx.propagate(),
        }
    }

    pub(super) fn next_tab(&mut self, _: &NextTab, _: &mut Window, cx: &mut Context<Self>) {
        self.step_tab(true, cx);
    }

    pub(super) fn previous_tab(&mut self, _: &PreviousTab, _: &mut Window, cx: &mut Context<Self>) {
        self.step_tab(false, cx);
    }

    fn step_tab(&mut self, forward: bool, cx: &mut Context<Self>) {
        let next = self.side_panel(cx).and_then(|(_, tabs)| {
            let group = tabs.focused();
            Some((group, tabs.next_tab(group, forward)?))
        });
        match next {
            Some((group, index)) if !self.is_only_tab(group, cx) => {
                self.select_panel_tab(group, index, cx)
            }
            // On a Mac the key then goes to another thread, as outside the panel.
            _ => cx.propagate(),
        }
    }

    fn is_only_tab(&self, group: u64, cx: &App) -> bool {
        self.side_panel(cx)
            .and_then(|(_, tabs)| tabs.group(group).map(|group| group.tabs.len() < 2))
            .unwrap_or(true)
    }

    /// What the button at the end of the focused group's tabs does.
    pub(super) fn toggle_full_screen(
        &mut self,
        _: &ToggleFullScreen,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some((_, tabs)) = self.side_panel(cx) {
            self.toggle_panel_large(tabs.focused(), cx);
        }
    }

    /// The group fills the panel, or the panel the thread's place too, or the way back.
    pub(super) fn toggle_panel_large(&mut self, group: u64, cx: &mut Context<Self>) {
        let Some((_, tabs)) = self.side_panel(cx) else {
            return;
        };
        let has_groups = tabs.group_count() > 1;
        if has_groups && tabs.zoomed() == Some(group) {
            self.toggle_panel_zoom(group, cx);
        } else if !self.lacks_panel_room {
            self.toggle_panel_full_screen(cx);
        } else if has_groups {
            self.toggle_panel_zoom(group, cx);
        }
    }
}
