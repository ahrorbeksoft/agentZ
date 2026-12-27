//! 🌐 (fn) as dictation's key in the composer, as Ovoz has it (`design/app/decisions.md`,
//! topic 14 B): held alone, it dictates until it's let go; a double-tap goes hands-free, and
//! a tap then stops. Only while agentZ's window has focus: no event tap, no global key.
//!
//! macOS reports the key as a flags change (`ModifiersChangedEvent` with `function`), never as
//! a key. 🌐 is also a modifier (🌐⌫, 🌐←, 🌐F1), so a press starts dictating only once it has
//! been held alone for the shortcut's hold threshold, and a key in between makes it a
//! shortcut instead. Arrow keys carry the function flag on their own key events, but GPUI
//! takes it off those (`gpui_macos/src/events.rs`), and they send no flags change.

use std::time::Duration;

use gpui::{Context, KeyDownEvent, Modifiers, Task, Window};
use web_time::Instant;

use crate::app_settings::AppSettingsStore;
use crate::dictation::session::{DictationSession, SHORTCUT_HOLD};

use super::AgentView;

/// Ovoz's double-tap: the second press within this of the first tap's release.
const DOUBLE_TAP: Duration = Duration::from_millis(300);

/// Where a press of 🌐 is.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Press {
    #[default]
    Up,
    /// Down alone and not yet held long enough; a key or another modifier cancels it.
    Pending,
    /// Down, but not dictation's: a key came, or there was nothing to start.
    Ignored,
    /// Down while a dictation runs: letting go alone finishes it.
    Stopping,
    /// Held to talk: letting go finishes.
    Holding,
    /// The double-tap's second press started hands-free; letting go leaves it on.
    HandsFree,
}

/// The composer's 🌐 gesture.
#[derive(Default)]
pub(crate) struct FnKey {
    press: Press,
    /// When a quick tap alone last came up, for a second press to go hands-free.
    last_tap: Option<Instant>,
    /// Starts dictating once the press has been held alone long enough.
    hold: Option<Task<()>>,
}

impl FnKey {
    /// Whether the press that started a dictation is still down.
    pub(super) fn is_held(&self) -> bool {
        matches!(self.press, Press::Holding | Press::HandsFree)
    }

    fn cancel(&mut self) {
        self.press = Press::Ignored;
        self.hold = None;
        self.last_tap = None;
    }
}

/// Whether 🌐 dictates here: only macOS's keyboards report it (tests drive it everywhere),
/// and Settings › Dictation can turn it off.
fn enabled(cx: &gpui::App) -> bool {
    cfg!(any(target_os = "macos", test))
        && AppSettingsStore::global(cx)
            .read(cx)
            .settings()
            .dictation
            .fn_key
}

impl AgentView {
    /// 🌐 went down or up, or another modifier changed while it's down.
    pub(super) fn fn_key_modifiers_changed(
        &mut self,
        modifiers: Modifiers,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let alone = modifiers == Modifiers::function();
        match self.fn_key.press {
            Press::Up if alone => self.fn_key_down(window, cx),
            Press::Up => {}
            _ if !modifiers.function => self.fn_key_up(cx),
            // 🌐 with ⇧, ⌃, ⌥ or ⌘ is a shortcut, not dictation's; a dictation already under
            // way goes on.
            Press::Pending | Press::Stopping if !alone => self.fn_key.cancel(),
            _ => {}
        }
    }

    /// A key went down: while 🌐 is down alone and nothing has started, it's a shortcut.
    pub(in crate::agent_view) fn dictation_key_down(
        &mut self,
        _: &KeyDownEvent,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        match self.fn_key.press {
            Press::Pending | Press::Stopping => self.fn_key.cancel(),
            _ => self.fn_key.last_tap = None,
        }
    }

    fn fn_key_down(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let last_tap = self.fn_key.last_tap.take();
        if !enabled(cx) {
            self.fn_key.press = Press::Ignored;
            return;
        }
        if DictationSession::global(cx).read(cx).is_active() {
            self.fn_key.press = Press::Stopping;
            return;
        }
        if !self.dictation_available(cx) {
            self.fn_key.press = Press::Ignored;
            return;
        }
        if last_tap.is_some_and(|released| released.elapsed() < DOUBLE_TAP) {
            self.fn_key.press = Press::HandsFree;
            self.start_fn_dictation(cx);
            return;
        }
        self.fn_key.press = Press::Pending;
        self.fn_key.hold = Some(cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(SHORTCUT_HOLD).await;
            this.update_in(cx, |this, window, cx| {
                // The window's modifiers are the last it heard, so a change this view missed
                // (focus moved away and back) still keeps it from starting.
                if this.fn_key.press == Press::Pending
                    && window.modifiers() == Modifiers::function()
                {
                    this.fn_key.press = Press::Holding;
                    this.fn_key.hold = None;
                    this.start_fn_dictation(cx);
                }
            })
            .ok();
        }));
    }

    fn fn_key_up(&mut self, cx: &mut Context<Self>) {
        let press = std::mem::take(&mut self.fn_key.press);
        self.fn_key.hold = None;
        match press {
            Press::Pending => self.fn_key.last_tap = Some(Instant::now()),
            Press::Holding | Press::Stopping => DictationSession::finish(cx),
            Press::Up | Press::Ignored | Press::HandsFree => {}
        }
    }

    fn start_fn_dictation(&mut self, cx: &mut Context<Self>) {
        let session = DictationSession::global(cx);
        if session.read(cx).is_active() || !self.dictation_available(cx) {
            return;
        }
        let start = self.thread_dictation_start(cx);
        DictationSession::start_thread_dictation(cx.entity(), start, cx);
    }
}
