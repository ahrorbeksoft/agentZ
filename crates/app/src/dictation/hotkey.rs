//! The optional push-to-talk key. A Core Graphics event tap sees it while another app has
//! focus and consumes its key events there, as Dictator's `DictationEventTap` does. The tap is installed
//! only when macOS already says agentZ is Accessibility-trusted; checking is read-only, so it
//! never opens the system permission prompt.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Instant;

use core_foundation::base::TCFType as _;
use core_foundation::mach_port::{CFMachPort, CFMachPortInvalidate, CFMachPortRef};
use core_foundation::runloop::{CFRunLoop, CFRunLoopSource, kCFRunLoopCommonModes};
use core_graphics::event::{
    CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement, CGEventType, EventField,
};
use futures::StreamExt as _;
use futures::channel::mpsc::UnboundedSender;
use gpui::{App, Global, Subscription, Task};

use super::output::accessibility_trusted;
use super::push_gesture::{PushAction, PushGesture};
use crate::app_settings::{AppSettingsStore, DictationPushKey, DictationPushMode};
use crate::shell::Shell;

const SHIFT: u64 = 0x0002_0000;
const CONTROL: u64 = 0x0004_0000;
const OPTION: u64 = 0x0008_0000;
const COMMAND: u64 = 0x0010_0000;
const FUNCTION: u64 = 0x0080_0000;
const MODIFIERS: u64 = SHIFT | CONTROL | OPTION | COMMAND | FUNCTION;

#[derive(Clone, Debug, PartialEq, Eq)]
enum PushBinding {
    Off,
    RightOption,
    RightCommand,
    Fn,
    Custom { key_code: u16, modifiers: u64 },
}

impl PushBinding {
    fn has_key(&self) -> bool {
        matches!(self, Self::Custom { .. })
    }
}

struct HotkeyState {
    binding: PushBinding,
    mode: DictationPushMode,
    gesture: PushGesture,
    trigger_down: bool,
}

impl HotkeyState {
    fn new() -> Self {
        Self::configured(PushBinding::Off, DictationPushMode::HoldOrDoubleTap)
    }

    fn configured(binding: PushBinding, mode: DictationPushMode) -> Self {
        Self {
            gesture: PushGesture::new(mode, binding.has_key()),
            binding,
            mode,
            trigger_down: false,
        }
    }

    fn configure(&mut self, binding: PushBinding, mode: DictationPushMode) {
        if self.binding != binding || self.mode != mode {
            *self = Self::configured(binding, mode);
        }
    }

    /// Returns the action the gesture made, and whether this event belongs to the key and so
    /// shouldn't reach the app it was typed in.
    fn event(
        &mut self,
        event_type: CGEventType,
        key_code: u16,
        flags: u64,
        at: u64,
    ) -> (Option<PushAction>, bool) {
        self.gesture.expire(at);
        let down = match (&self.binding, event_type) {
            (PushBinding::Off, _) => return (None, false),
            (PushBinding::RightOption, CGEventType::FlagsChanged) if key_code == 0x3D => {
                flags & OPTION != 0 && flags & MODIFIERS == OPTION
            }
            (PushBinding::RightCommand, CGEventType::FlagsChanged) if key_code == 0x36 => {
                flags & COMMAND != 0 && flags & MODIFIERS == COMMAND
            }
            (PushBinding::Fn, CGEventType::FlagsChanged) if matches!(key_code, 0x3F | 179) => {
                flags & FUNCTION != 0 && flags & MODIFIERS == FUNCTION
            }
            (
                PushBinding::Custom {
                    key_code: wanted,
                    modifiers,
                },
                CGEventType::KeyDown,
            ) if key_code == *wanted => flags & MODIFIERS == *modifiers,
            (
                PushBinding::Custom {
                    key_code: wanted, ..
                },
                CGEventType::KeyUp,
            ) if key_code == *wanted && self.trigger_down => false,
            (PushBinding::RightOption | PushBinding::RightCommand | PushBinding::Fn, _)
                if self.trigger_down && matches!(event_type, CGEventType::FlagsChanged) =>
            {
                false
            }
            _ => return (None, false),
        };
        // With a modifier binding, a flags-changed event for another modifier arriving while
        // the trigger is down must not look like its release.
        let is_trigger_event = match &self.binding {
            PushBinding::RightOption => key_code == 0x3D,
            PushBinding::RightCommand => key_code == 0x36,
            PushBinding::Fn => matches!(key_code, 0x3F | 179),
            PushBinding::Custom {
                key_code: wanted, ..
            } => key_code == *wanted,
            PushBinding::Off => false,
        };
        if !is_trigger_event {
            return (None, false);
        }
        let was_down = self.trigger_down;
        if down == was_down {
            // Key repeat, or the second half of a modifier chord still down. It belongs to the
            // push-to-talk key but is not another gesture.
            return (None, was_down || down);
        }
        self.trigger_down = down;
        let action = if down {
            self.gesture.down(at)
        } else {
            self.gesture.up(at)
        };
        (action, true)
    }
}

struct TapGuard {
    tap: CGEventTap<'static>,
    source: CFRunLoopSource,
}

impl Drop for TapGuard {
    /// Releasing the source isn't enough: the run loop retains it, so the tap would listen on
    /// after its setting was turned off. Invalidate it before the callback box can drop.
    fn drop(&mut self) {
        unsafe {
            CGEventTapEnable(self.tap.mach_port.as_concrete_TypeRef(), false);
            CFRunLoop::get_main().remove_source(&self.source, kCFRunLoopCommonModes);
            CFMachPortInvalidate(self.tap.mach_port.as_concrete_TypeRef());
        }
    }
}

unsafe extern "C" {
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
}

struct PushMonitor {
    state: Arc<Mutex<HotkeyState>>,
    tap: Rc<RefCell<Option<TapGuard>>>,
    actions: UnboundedSender<PushAction>,
    _settings: Subscription,
    _actions: Task<()>,
}

impl Global for PushMonitor {}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

fn custom_key_code(key: &str) -> Option<u16> {
    Some(match key {
        "a" => 0,
        "s" => 1,
        "d" => 2,
        "f" => 3,
        "h" => 4,
        "g" => 5,
        "z" => 6,
        "x" => 7,
        "c" => 8,
        "v" => 9,
        "b" => 11,
        "q" => 12,
        "w" => 13,
        "e" => 14,
        "r" => 15,
        "y" => 16,
        "t" => 17,
        "1" => 18,
        "2" => 19,
        "3" => 20,
        "4" => 21,
        "6" => 22,
        "5" => 23,
        "=" => 24,
        "9" => 25,
        "7" => 26,
        "-" => 27,
        "8" => 28,
        "0" => 29,
        "]" => 30,
        "o" => 31,
        "u" => 32,
        "[" => 33,
        "i" => 34,
        "p" => 35,
        "enter" => 36,
        "l" => 37,
        "j" => 38,
        "'" => 39,
        "k" => 40,
        ";" => 41,
        "\\" => 42,
        "," => 43,
        "/" => 44,
        "n" => 45,
        "m" => 46,
        "." => 47,
        "tab" => 48,
        "space" => 49,
        "`" => 50,
        "backspace" => 51,
        "escape" => 53,
        "f17" => 64,
        "f18" => 79,
        "f19" => 80,
        "f20" => 90,
        "f5" => 96,
        "f6" => 97,
        "f7" => 98,
        "f3" => 99,
        "f8" => 100,
        "f9" => 101,
        "f11" => 103,
        "f13" => 105,
        "f16" => 106,
        "f14" => 107,
        "f10" => 109,
        "f12" => 111,
        "f15" => 113,
        "home" => 115,
        "pageup" => 116,
        "delete" => 117,
        "f4" => 118,
        "end" => 119,
        "f2" => 120,
        "pagedown" => 121,
        "f1" => 122,
        "left" => 123,
        "right" => 124,
        "down" => 125,
        "up" => 126,
        _ => return None,
    })
}

fn custom_binding(shortcut: &str) -> Option<PushBinding> {
    // Settings writes modifiers first, in `ctrl-alt-shift-cmd-fn-key` order. Joining the rest
    // again keeps "-" itself usable as the key.
    let mut parts = shortcut.split('-').peekable();
    let mut mask = 0;
    while let Some(part) = parts.peek().copied() {
        let bit = match part {
            "ctrl" => CONTROL,
            "alt" => OPTION,
            "shift" => SHIFT,
            "cmd" => COMMAND,
            "fn" => FUNCTION,
            _ => break,
        };
        mask |= bit;
        parts.next();
    }
    let key = parts.collect::<Vec<_>>().join("-");
    let key_code = custom_key_code(&key)?;
    Some(PushBinding::Custom {
        key_code,
        modifiers: mask,
    })
}

fn binding(key: &DictationPushKey) -> PushBinding {
    match key {
        DictationPushKey::Off => PushBinding::Off,
        DictationPushKey::RightOption => PushBinding::RightOption,
        DictationPushKey::RightCommand => PushBinding::RightCommand,
        DictationPushKey::Fn => PushBinding::Fn,
        DictationPushKey::Custom(shortcut) => custom_binding(shortcut).unwrap_or(PushBinding::Off),
    }
}

fn install_tap(
    state: Arc<Mutex<HotkeyState>>,
    actions: UnboundedSender<PushAction>,
) -> Option<TapGuard> {
    let started = Instant::now();
    // The closure is built before its tap exists, so the port goes through this cell as a
    // plain address; keeping the CF type here would make the cell needlessly non-Send.
    let port = Arc::new(Mutex::new(None::<usize>));
    let tap_port = port.clone();
    // Dictator's active key tap is in the annotated session rather than at the HID point: it
    // still hears the user in other apps, while staying at the layer Accessibility covers.
    let tap = CGEventTap::new(
        CGEventTapLocation::AnnotatedSession,
        CGEventTapPlacement::HeadInsertEventTap,
        CGEventTapOptions::Default,
        vec![
            CGEventType::KeyDown,
            CGEventType::KeyUp,
            CGEventType::FlagsChanged,
        ],
        move |_, event_type, event| {
            if event.get_integer_value_field(EventField::EVENT_SOURCE_USER_DATA)
                == crate::dictation::SYNTHETIC_EVENT_MARKER
            {
                return Some(event.clone());
            }
            if matches!(
                event_type,
                CGEventType::TapDisabledByTimeout | CGEventType::TapDisabledByUserInput
            ) {
                if let Some(port) = *lock(&tap_port) {
                    unsafe { CGEventTapEnable(port as CFMachPortRef, true) };
                }
                return Some(event.clone());
            }
            let key_code = event.get_integer_value_field(EventField::KEYBOARD_EVENT_KEYCODE) as u16;
            let flags = event.get_flags().bits();
            let at = started.elapsed().as_millis() as u64;
            let (action, consume) = lock(&state).event(event_type, key_code, flags, at);
            if let Some(action) = action
                && let Err(error) = actions.unbounded_send(action)
            {
                log::info!("dictation's push-to-talk action had nowhere to go: {error}");
            }
            if consume && !matches!(event_type, CGEventType::FlagsChanged) {
                // core-graphics 0.24 turns a callback's None back into the original event
                // instead of the null the C API uses to consume it. A Null event is what the
                // system itself passes down for no key, so changing the copy consumes it too.
                // Dictator doesn't swallow flags changes: a modifier alone types nothing, and
                // the focused app should still see the keyboard as it is.
                let consumed = event.clone();
                consumed.set_type(CGEventType::Null);
                Some(consumed)
            } else {
                Some(event.clone())
            }
        },
    )
    .ok()?;
    *lock(&port) = Some(tap.mach_port.as_concrete_TypeRef() as usize);
    let source = tap.mach_port.create_runloop_source(0).ok()?;
    unsafe {
        CFRunLoop::get_main().add_source(&source, kCFRunLoopCommonModes);
    }
    tap.enable();
    Some(TapGuard { tap, source })
}

fn configure(
    cx: &App,
    state: &Arc<Mutex<HotkeyState>>,
    tap: &Rc<RefCell<Option<TapGuard>>>,
    actions: UnboundedSender<PushAction>,
) {
    let settings = &AppSettingsStore::global(cx).read(cx).settings().dictation;
    let binding = binding(&settings.push_to_talk_key);
    let enabled = binding != PushBinding::Off;
    lock(state).configure(binding, settings.push_to_talk_mode);
    let mut tap = tap.borrow_mut();
    if !enabled || !accessibility_trusted() {
        tap.take();
        return;
    }
    if tap.is_none() {
        *tap = install_tap(state.clone(), actions);
        if tap.is_none() {
            log::info!("couldn't install dictation's push-to-talk event tap");
        }
    }
}

fn active_shell(cx: &mut App) -> Option<gpui::Entity<Shell>> {
    cx.windows().into_iter().find_map(|handle| {
        handle
            .update(cx, |_, window, _| {
                window
                    .is_window_active()
                    .then(|| window.root::<Shell>().flatten())
            })
            .ok()
            .flatten()
            .flatten()
    })
}

fn push_action(action: PushAction, cx: &mut App) {
    match action {
        PushAction::Start => {
            if super::session::DictationSession::global(cx)
                .read(cx)
                .is_active()
            {
                return;
            }
            let started_in_thread = active_shell(cx).is_some_and(|shell| {
                shell.update(cx, |shell, cx| shell.start_dictation_in_active_thread(cx))
            });
            if !started_in_thread {
                super::session::DictationSession::start_external(cx);
            }
        }
        PushAction::Finish => super::session::DictationSession::finish(cx),
    }
}

pub(crate) fn init(cx: &mut App) {
    if cx.try_global::<PushMonitor>().is_some() {
        return;
    }
    let (actions, mut incoming) = futures::channel::mpsc::unbounded();
    let state = Arc::new(Mutex::new(HotkeyState::new()));
    let tap = Rc::new(RefCell::new(None));
    configure(cx, &state, &tap, actions.clone());
    let settings = {
        let state = state.clone();
        let tap = tap.clone();
        let actions = actions.clone();
        cx.observe(&AppSettingsStore::global(cx), move |_, cx| {
            configure(cx, &state, &tap, actions.clone())
        })
    };
    let actions_task = cx.spawn(async move |cx| {
        while let Some(action) = incoming.next().await {
            cx.update(|cx| push_action(action, cx));
        }
    });
    cx.set_global(PushMonitor {
        state,
        tap,
        actions,
        _settings: settings,
        _actions: actions_task,
    });
}

/// Tries the event tap again, as coming back to agentZ from System Settings does. Granting
/// Accessibility itself is still only ever done by the user there.
pub(crate) fn configure_now(cx: &App) {
    if let Some(monitor) = cx.try_global::<PushMonitor>() {
        configure(cx, &monitor.state, &monitor.tap, monitor.actions.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_shortcuts_become_key_codes_and_modifiers() {
        assert_eq!(
            custom_binding("ctrl-alt-v"),
            Some(PushBinding::Custom {
                key_code: 9,
                modifiers: CONTROL | OPTION,
            })
        );
        assert_eq!(
            custom_binding("-"),
            Some(PushBinding::Custom {
                key_code: 27,
                modifiers: 0,
            })
        );
        assert_eq!(
            custom_binding("shift-space"),
            Some(PushBinding::Custom {
                key_code: 49,
                modifiers: SHIFT,
            })
        );
        assert_eq!(custom_binding("shift"), None);
    }

    #[test]
    fn a_custom_key_is_pressed_and_released_with_its_chord() {
        let mut state = HotkeyState::configured(
            custom_binding("ctrl-alt-v").expect("the custom key parses"),
            DictationPushMode::Hold,
        );
        let flags = CONTROL | OPTION;
        assert_eq!(
            state.event(CGEventType::KeyDown, 9, flags, 0),
            (Some(PushAction::Start), true)
        );
        assert_eq!(
            state.event(CGEventType::KeyDown, 9, flags, 100),
            (None, true)
        );
        assert_eq!(
            state.event(CGEventType::KeyUp, 9, flags, 400),
            (Some(PushAction::Finish), true)
        );
    }
}
