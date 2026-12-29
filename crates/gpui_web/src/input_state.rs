//! What the browser's events mean for GPUI, apart from the browser, so tests run it anywhere:
//! which touch a pointer is, and the modifiers a keystroke keeps.

use gpui::{Modifiers, TouchId};
use gpui_util::collections::FxHashMap;

#[derive(Default)]
pub(crate) struct TouchIds {
    next: u64,
    active: FxHashMap<i32, TouchId>,
}

impl TouchIds {
    pub(crate) fn start(&mut self, pointer_id: i32) -> Option<TouchId> {
        let next = self.next.checked_add(1)?;
        let touch_id = TouchId(self.next);
        self.next = next;
        self.active.insert(pointer_id, touch_id);
        Some(touch_id)
    }

    pub(crate) fn active(&self, pointer_id: i32) -> Option<TouchId> {
        self.active.get(&pointer_id).copied()
    }

    pub(crate) fn end(&mut self, pointer_id: i32) -> Option<TouchId> {
        self.active.remove(&pointer_id)
    }
}

/// The modifiers a line break from `beforeinput` is dispatched with: Shift when the key
/// event before it held Shift, so Shift+Enter stays a new line where Enter submits. The
/// software keyboard's own Enter carries no modifiers.
pub(crate) fn line_break_modifiers(held: Modifiers) -> Modifiers {
    Modifiers {
        shift: held.shift,
        ..Modifiers::default()
    }
}

/// Drops Shift from symbol keystrokes, as GPUI's Linux platform does.
pub(crate) fn keystroke_modifiers(key: &str, mut modifiers: Modifiers) -> Modifiers {
    // Browsers report the shifted character as the key (Shift+1 arrives as `!`),
    // so keeping Shift would produce `shift-!`, which never matches a `!`
    // binding. Shift stays on letters, where it distinguishes case, and on named
    // keys such as `tab` and `enter`.
    if modifiers.shift && key.chars().count() == 1 && key.to_lowercase() == key.to_uppercase() {
        modifiers.shift = false;
    }
    modifiers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_break_modifiers_keep_only_shift() {
        assert_eq!(
            line_break_modifiers(Modifiers::default()),
            Modifiers::default()
        );
        assert_eq!(line_break_modifiers(Modifiers::shift()), Modifiers::shift());
        assert_eq!(
            line_break_modifiers(Modifiers::control_shift()),
            Modifiers::shift()
        );
        assert_eq!(
            line_break_modifiers(Modifiers {
                control: true,
                alt: true,
                shift: false,
                platform: true,
                function: true,
            }),
            Modifiers::default()
        );
    }

    #[test]
    fn browser_pointer_id_reuse_gets_a_new_touch_id() {
        let mut touch_ids = TouchIds::default();
        let first = touch_ids.start(7).expect("first touch id");
        let concurrent = touch_ids.start(8).expect("concurrent touch id");

        assert_ne!(first, concurrent);
        assert_eq!(touch_ids.active(7), Some(first));
        assert_eq!(touch_ids.end(7), Some(first));
        assert_eq!(touch_ids.active(7), None);

        let reused = touch_ids.start(7).expect("reused pointer touch id");
        assert_ne!(reused, first);
        assert_ne!(reused, concurrent);
    }

    #[test]
    fn shift_is_dropped_only_from_symbol_keys() {
        let shift = Modifiers::shift();
        assert_eq!(keystroke_modifiers("!", shift), Modifiers::none());
        assert_eq!(keystroke_modifiers("?", shift), Modifiers::none());
        assert_eq!(keystroke_modifiers("a", shift), shift);
        assert_eq!(keystroke_modifiers("tab", shift), shift);
        let control_shift = Modifiers::control_shift();
        assert_eq!(
            keystroke_modifiers("!", control_shift),
            Modifiers::control()
        );
    }
}
