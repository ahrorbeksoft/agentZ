//! What going back goes through on a phone, on every target so it can be tested headlessly:
//! Android's Back, the browser's swipe from the edge and its Back button all close what's on
//! top (a menu, a dialog, a sheet, a pushed page) and then the thread, and leave the app only
//! from the list. `browser.rs` keeps the browser's history as deep as [`Shell::back_stack`], so
//! there's an entry for each to take away.

// Natively only its tests use it.
#![cfg_attr(not(any(test, target_family = "wasm")), allow(dead_code))]

use gpui::{Context, Window};

use super::Shell;
use super::mobile_layers::MobileLayer;
use crate::machines::{Machines, Scope};
use crate::web_routes::Route;

/// One thing going back leaves.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BackEntry {
    /// A page with an address of its own.
    Page(Route),
    /// Something over the page: it keeps the page's address.
    Layer(Layer),
}

/// What can be over a page, from the bottom up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Layer {
    /// The list of one project or of the chats, picked in place of all.
    Scope,
    /// The list's search.
    Search,
    /// A thread's name being typed in the list.
    Rename,
    /// The thread's terminals in its place.
    Terminals,
    /// The thread's Changes in its place.
    Changes,
    /// A file over the thread, or over its changes.
    File,
    /// The thread's find bar.
    Find,
    /// A page of Settings pushed over its list, or over another of its pages.
    SettingsPage,
    /// The thread's own sheet: its menu, its settings, what to add, a message's actions.
    ThreadSheet,
    /// An image of the thread's, over the whole window.
    ThreadOverlay,
    /// A dialog, a picker or a form.
    Dialog,
    /// A menu.
    Menu,
}

/// What the browser's history needs to match the app.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum HistoryStep {
    /// Go back this many entries, which are no longer shown.
    Back(usize),
    /// The top entry names something else now.
    Replace(BackEntry),
    /// One more.
    Push(BackEntry),
}

/// The next step from the entries the browser has to those `wanted`, if they differ.
pub(super) fn next_step(entries: &[BackEntry], wanted: &[BackEntry]) -> Option<HistoryStep> {
    let same = entries
        .iter()
        .zip(wanted)
        .take_while(|(entry, wanted)| entry == wanted)
        .count();
    if entries.len() > wanted.len() {
        return Some(HistoryStep::Back(entries.len() - wanted.len()));
    }
    if same < entries.len() {
        // Only the top entry can be renamed where it is.
        return Some(if same + 1 == entries.len() {
            HistoryStep::Replace(wanted[same])
        } else {
            HistoryStep::Back(entries.len() - same - 1)
        });
    }
    wanted.get(same).copied().map(HistoryStep::Push)
}

/// The pickers that open as menus do, with keys of their own, Escape as `menu::Cancel` among
/// them, around a field that has the focus.
const PICKER_CONTEXTS: [&str; 2] = [
    crate::project_switcher::KEY_CONTEXT,
    crate::branch_picker::KEY_CONTEXT,
];

/// Whether a menu has the focus: every menu's own keys are in this context.
fn is_menu_focused(window: &Window) -> bool {
    let contexts = window.context_stack();
    contexts
        .last()
        .is_some_and(|context| context.contains("menu"))
        || contexts.iter().any(|context| {
            PICKER_CONTEXTS
                .iter()
                .any(|picker| context.contains(picker))
        })
}

impl Shell {
    /// What's shown on a phone, from the list up.
    pub(super) fn back_stack(&self, window: &Window, cx: &gpui::App) -> Vec<BackEntry> {
        let mut stack = vec![BackEntry::Page(Route::Home)];
        if self.machines.read(cx).scope(cx) != Scope::All {
            stack.push(BackEntry::Layer(Layer::Scope));
        }
        if self.mobile_showing_thread
            && let Some(thread) = self.active_thread
        {
            // A subthread's thread is under it, as Back goes there.
            let ancestors = self.mobile_ancestors(cx);
            stack.extend(
                ancestors
                    .into_iter()
                    .rev()
                    .chain([thread])
                    .map(|thread| BackEntry::Page(Route::Thread(thread))),
            );
            match self.mobile_layer_under_file(cx) {
                Some(MobileLayer::Changes(_)) => stack.push(BackEntry::Layer(Layer::Changes)),
                Some(MobileLayer::Terminals(_)) => stack.push(BackEntry::Layer(Layer::Terminals)),
                Some(MobileLayer::File(_)) | None => {}
            }
            if self.mobile_file().is_some() {
                stack.push(BackEntry::Layer(Layer::File));
            } else if self
                .phone_thread_view()
                .is_some_and(|view| view.read(cx).is_renaming())
            {
                stack.push(BackEntry::Layer(Layer::Rename));
            } else if self.mobile_layer(cx).is_none()
                && self
                    .phone_thread_view()
                    .is_some_and(|view| view.read(cx).is_finding())
            {
                stack.push(BackEntry::Layer(Layer::Find));
            }
        } else if self.sidebar.read(cx).is_renaming() {
            stack.push(BackEntry::Layer(Layer::Rename));
        } else if self.sidebar.read(cx).is_searching_on_phone(window, cx) {
            stack.push(BackEntry::Layer(Layer::Search));
        }
        if let Some((page, _)) = &self.settings_page {
            stack.push(BackEntry::Page(Route::Settings));
            // One for each level, as each Back closes one: an entry added after a Back, with
            // no touch in between, is one Chrome may skip.
            let pages = page.read(cx).phone_page_depth();
            stack.extend(std::iter::repeat_n(
                BackEntry::Layer(Layer::SettingsPage),
                pages,
            ));
        } else if self.usage_sheet.is_some() {
            stack.push(BackEntry::Page(self.current_route(window)));
        } else if let Some(view) = self.phone_thread_view() {
            if view.read(cx).has_phone_sheet() {
                stack.push(BackEntry::Layer(Layer::ThreadSheet));
            }
            if view.read(cx).has_overlay() {
                stack.push(BackEntry::Layer(Layer::ThreadOverlay));
            }
        }
        if self.shown_modal(cx).is_some() {
            stack.push(BackEntry::Layer(Layer::Dialog));
            // A confirmation the account dialog asks for gives it back.
            if self.account_dialog.is_some() && self.confirm_dialog.is_some() {
                stack.push(BackEntry::Layer(Layer::Dialog));
            }
        }
        if self.switcher_handle.is_deployed() || is_menu_focused(window) {
            stack.push(BackEntry::Layer(Layer::Menu));
        }
        stack
    }

    /// The thread's view a phone shows.
    fn phone_thread_view(&self) -> Option<gpui::Entity<crate::agent_view::AgentView>> {
        if !self.mobile_showing_thread {
            return None;
        }
        match &self.open_threads.get(&self.active_thread?)?.view {
            super::ThreadView::Agent(view) => Some(view.clone()),
            _ => None,
        }
    }

    /// Closes what's on top, as Back does; `false` at the list, where there's nothing to close.
    pub(super) fn go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let stack = self.back_stack(window, cx);
        match stack.last() {
            Some(BackEntry::Layer(Layer::Menu)) if self.switcher_handle.is_deployed() => {
                self.switcher_handle.hide(cx);
            }
            Some(BackEntry::Layer(Layer::Menu)) => {
                window.dispatch_action(Box::new(menu::Cancel), cx);
            }
            Some(BackEntry::Layer(Layer::Dialog)) => self.dismiss_modal(window, cx),
            Some(BackEntry::Layer(Layer::ThreadSheet)) => {
                if let Some(view) = self.phone_thread_view() {
                    view.update(cx, |view, cx| view.close_phone_sheet(cx));
                }
            }
            Some(BackEntry::Layer(Layer::ThreadOverlay)) => {
                if let Some(view) = self.phone_thread_view() {
                    view.update(cx, |view, cx| view.close_overlay(window, cx));
                }
            }
            Some(BackEntry::Layer(Layer::SettingsPage)) => {
                if let Some((page, _)) = &self.settings_page {
                    page.update(cx, |page, cx| page.mobile_back(window, cx));
                }
            }
            Some(BackEntry::Layer(Layer::Search)) => {
                self.sidebar
                    .update(cx, |sidebar, cx| sidebar.leave_phone_search(window, cx));
            }
            Some(BackEntry::Layer(Layer::Scope)) => Machines::set_scope(Scope::All, cx),
            Some(BackEntry::Layer(Layer::Rename)) => {
                if let Some(view) = self.phone_thread_view() {
                    view.update(cx, |view, cx| view.cancel_rename(window, cx));
                    window.dismiss_virtual_keyboard();
                } else {
                    self.sidebar
                        .update(cx, |sidebar, cx| sidebar.leave_phone_rename(window, cx));
                }
            }
            Some(BackEntry::Layer(Layer::Find)) => {
                if let Some(view) = self.phone_thread_view() {
                    view.update(cx, |view, cx| view.close_find(window, cx));
                }
            }
            Some(BackEntry::Layer(Layer::Changes | Layer::Terminals | Layer::File))
            | Some(BackEntry::Page(Route::Thread(_))) => self.mobile_back(window, cx),
            Some(BackEntry::Page(Route::Settings)) => self.close_settings(window, cx),
            Some(BackEntry::Page(Route::Usage | Route::Stats)) => {
                self.close_usage_sheet(window, cx);
            }
            Some(BackEntry::Page(Route::Home)) | None => return false,
        }
        cx.notify();
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::machines::{MachineId, ThreadKey};
    use projects::ThreadId;

    fn thread(id: u64) -> BackEntry {
        BackEntry::Page(Route::Thread(ThreadKey {
            machine: MachineId::Remote(1),
            thread: ThreadId(id),
        }))
    }

    const HOME: BackEntry = BackEntry::Page(Route::Home);
    const SETTINGS: BackEntry = BackEntry::Page(Route::Settings);
    const DIALOG: BackEntry = BackEntry::Layer(Layer::Dialog);

    /// The steps taken one after the other, and the entries they end with.
    fn steps(mut entries: Vec<BackEntry>, wanted: &[BackEntry]) -> Vec<HistoryStep> {
        let mut steps = Vec::new();
        while let Some(step) = next_step(&entries, wanted) {
            assert!(steps.len() < 10, "never settles: {steps:?}");
            steps.push(step);
            match step {
                HistoryStep::Back(count) => {
                    assert!(count < entries.len(), "leaves the app");
                    entries.truncate(entries.len() - count);
                }
                HistoryStep::Replace(entry) => {
                    entries.pop();
                    entries.push(entry);
                }
                HistoryStep::Push(entry) => entries.push(entry),
            }
        }
        assert_eq!(entries, wanted);
        steps
    }

    #[test]
    fn the_history_follows_what_is_shown() {
        use HistoryStep::*;
        // A thread's header goes back to the entry before, rather than adding the list again.
        assert_eq!(steps(vec![HOME, thread(1)], &[HOME]), [Back(1)]);
        // Closed by its own button, what was over the thread takes its entry with it.
        assert_eq!(
            steps(vec![HOME, thread(1), DIALOG], &[HOME, thread(1)]),
            [Back(1)]
        );
        // A notification's thread takes the open one's place, as going back leads to the list.
        assert_eq!(
            steps(vec![HOME, thread(1)], &[HOME, thread(2)]),
            [Replace(thread(2))]
        );
        // A page opened at a thread's address gets the list under it.
        assert_eq!(
            steps(vec![thread(1)], &[HOME, thread(1)]),
            [Replace(HOME), Push(thread(1))]
        );
        assert_eq!(
            steps(vec![HOME, thread(1), DIALOG], &[HOME, SETTINGS]),
            [Back(1), Replace(SETTINGS)]
        );
        assert_eq!(
            steps(vec![HOME, SETTINGS, DIALOG], &[HOME, thread(1), DIALOG]),
            [Back(1), Replace(thread(1)), Push(DIALOG)]
        );
        assert_eq!(next_step(&[HOME, thread(1)], &[HOME, thread(1)]), None);
    }
}
