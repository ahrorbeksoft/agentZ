//! The threads opened lately, whose views are kept hidden so going back to one shows its
//! conversation at once, as t3code's switch does, instead of loading it again from the
//! server and building every row anew.
//!
//! A kept thread doesn't count as open on the server (`AgentView::set_kept`): its agent stops
//! once idle and an empty draft is removed, as when its view closed, while its conversation
//! still follows the thread's changes.

use gpui::Context;

use super::{Shell, ThreadView};
use crate::dictation::session::DictationSession;
use crate::machines::ThreadKey;

/// How many threads besides the open one keep their views. Each holds its conversation and
/// parsed markdown, and the server sends it every change.
pub(super) const KEPT_THREADS: usize = 8;

impl Shell {
    /// Shows `active`, keeps the threads opened before it, most recent first, up to
    /// [`KEPT_THREADS`], and closes the rest. Terminal threads stay open, and so do the
    /// thread a dictation types into (its view is the session's target) and one with a secret
    /// typed in its card, which is nowhere else.
    pub(super) fn keep_recent_threads(&mut self, active: ThreadKey, cx: &mut Context<Self>) {
        self.recent_threads.retain(|key| *key != active);
        self.recent_threads.push(active);
        self.trim_kept_threads(cx);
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
                || matches!(&open_thread.view, ThreadView::Agent(view) if view.read(cx).has_typed_secret(cx))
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
