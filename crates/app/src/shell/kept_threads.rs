//! The threads opened lately, whose views are kept hidden so going back to one shows its
//! conversation at once, as t3code's switch does, instead of loading it again from the
//! server and building every row anew.
//!
//! A kept thread doesn't count as open on the server (`AgentView::set_kept`): its agent stops
//! once idle and an empty draft is removed, as when its view closed, while its conversation
//! still follows the thread's changes.
//!
//! A thread has one view, in the main area or in a tab of the side panel: it moves between
//! them, so what's typed in it, a dictation into it and where it's scrolled go along.

use collections::HashSet;
use gpui::{Context, Window};
use projects::ThreadId;

use super::{Shell, ThreadView};
use crate::dictation::session::DictationSession;
use crate::machines::ThreadKey;
use crate::panel_layouts::PanelLayouts;

/// How many threads besides the open one keep their views. Each holds its conversation and
/// parsed markdown, and the server sends it every change.
pub(super) const KEPT_THREADS: usize = 8;

impl Shell {
    /// Lets go of the panels' widths and tabs of threads that were deleted while the app didn't
    /// have them open. Once for each machine, as its list first arrives: one deleted later is
    /// seen as it goes, if it's open.
    pub(super) fn forget_deleted_threads(&mut self, cx: &mut Context<Self>) {
        for client in self.machines.read(cx).clients().to_vec() {
            let client = client.read(cx);
            let machine = client.machine();
            let store = client.projects().read(cx);
            if self.pruned_layouts.contains(&machine) || !store.has_snapshot() {
                continue;
            }
            self.pruned_layouts.insert(machine);
            let threads: HashSet<ThreadId> =
                store.threads().iter().map(|thread| thread.id).collect();
            PanelLayouts::forget_deleted(machine, |thread| threads.contains(&thread), cx);
        }
    }

    /// Shows `active`, keeps the threads opened before it, most recent first, up to
    /// [`KEPT_THREADS`], and closes the rest. Terminal threads stay open, and so do the
    /// thread a dictation types into (its view is the session's target) and one with a secret
    /// typed in its card or a draft its machine doesn't have yet, which are nowhere else.
    pub(super) fn keep_recent_threads(&mut self, active: ThreadKey, cx: &mut Context<Self>) {
        self.recent_threads.retain(|key| *key != active);
        self.recent_threads.push(active);
        self.trim_kept_threads(cx);
    }

    /// Gives a tab of the side panel its thread's view: the one kept hidden, or a new one.
    pub(super) fn view_in_tab(
        &mut self,
        key: ThreadKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.panel_views.contains_key(&key) {
            return;
        }
        let open_thread = match self.open_threads.remove(&key) {
            Some(open_thread) => open_thread,
            None => match self.start_thread(key, window, cx) {
                Some(open_thread) => open_thread,
                None => return,
            },
        };
        if let ThreadView::Agent(view) = &open_thread.view {
            view.update(cx, |view, cx| {
                view.set_kept(false, cx);
                view.show_in_panel_tab(cx);
            });
        }
        self.panel_views.insert(key, open_thread);
    }

    /// Gives the main area the thread's view: the one its tab has, the one kept hidden, or a
    /// new one. False where there's none.
    pub(super) fn view_in_main(
        &mut self,
        key: ThreadKey,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.open_threads.contains_key(&key) {
            let open_thread = match self.panel_views.remove(&key) {
                Some(open_thread) => open_thread,
                None => match self.start_thread(key, window, cx) {
                    Some(open_thread) => open_thread,
                    None => return false,
                },
            };
            self.open_threads.insert(key, open_thread);
        }
        if let Some(view) = self.agent_view(key) {
            view.update(cx, |view, cx| view.show_in_main_area(cx));
        }
        true
    }

    /// Keeps the views of tabs that aren't in the panel anymore, as left just before the open
    /// thread; a deleted thread's goes.
    pub(super) fn keep_tab_views(&mut self, gone: Vec<ThreadKey>, cx: &mut Context<Self>) {
        for key in gone {
            let Some(open_thread) = self.panel_views.remove(&key) else {
                continue;
            };
            let outlives_thread = matches!(
                &open_thread.view,
                ThreadView::Agent(view) if view.read(cx).outlives_thread(cx)
            );
            if self.thread(key, cx).is_none() && !outlives_thread {
                continue;
            }
            self.open_threads.insert(key, open_thread);
            self.note_just_left(key);
        }
        self.trim_kept_threads(cx);
    }

    /// Orders the thread among the recent ones as left just before the open one.
    pub(super) fn note_just_left(&mut self, key: ThreadKey) {
        self.recent_threads.retain(|recent| *recent != key);
        let active = self
            .recent_threads
            .iter()
            .position(|recent| Some(*recent) == self.active_thread)
            .unwrap_or(self.recent_threads.len());
        self.recent_threads.insert(active, key);
    }

    /// Closes the kept threads past [`KEPT_THREADS`], and has each remaining view shown or
    /// kept as it should be.
    pub(super) fn trim_kept_threads(&mut self, cx: &mut Context<Self>) {
        let open_threads = &self.open_threads;
        self.recent_threads
            .retain(|key| open_threads.contains_key(key));
        let dictation = DictationSession::global(cx).read(cx);
        let dictation_target = dictation
            .is_active()
            .then(|| dictation.target_key())
            .flatten();
        let active = self.active_thread;
        let kept: Vec<ThreadKey> = self
            .recent_threads
            .iter()
            .rev()
            .filter(|key| Some(**key) != active)
            .take(KEPT_THREADS)
            .copied()
            .collect();
        self.open_threads.retain(|key, open_thread| {
            Some(*key) == active
                || matches!(open_thread.view, ThreadView::Terminal(_))
                || Some(*key) == dictation_target
                || kept.contains(key)
                || matches!(&open_thread.view, ThreadView::Agent(view) if {
                    let view = view.read(cx);
                    view.has_typed_secret(cx) || view.has_unkept_draft(cx)
                })
        });
        let open_threads = &self.open_threads;
        self.recent_threads
            .retain(|key| open_threads.contains_key(key));
        for (key, open_thread) in &self.open_threads {
            if let ThreadView::Agent(view) = &open_thread.view {
                let kept = Some(*key) != active;
                view.update(cx, |view, cx| view.set_kept(kept, cx));
            }
        }
    }

    /// Whether the thread's view is kept hidden, for tests.
    #[cfg(test)]
    pub(super) fn is_kept(&self, key: ThreadKey, cx: &gpui::App) -> Option<bool> {
        match &self.open_threads.get(&key)?.view {
            ThreadView::Agent(view) => Some(view.read(cx).is_kept()),
            ThreadView::Terminal(_) => None,
        }
    }
}
