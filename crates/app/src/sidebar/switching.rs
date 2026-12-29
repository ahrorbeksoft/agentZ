//! Switching threads from the keyboard, as t3code's `thread.jump` and `thread.previous`/`next`
//! do: ⌘1–⌘9 open the first nine cards in the sidebar's order, ⌘⇧[ and ⌘⇧] (and ⌃⇧Tab and
//! ⌃Tab, t3code 14ff392f7) the card above or below the open one, going round past either end,
//! and holding ⌘ for a moment shows each card's key on it. The shell runs the keys; a focused
//! terminal keeps ⌃Tab, and the side panel ⌘⇧[ and ⌘⇧] on a Mac, for its tabs.

use std::rc::Rc;
use std::time::Duration;

use gpui::{Action, App, Context, KeyBinding, KeybindingKeystroke, Modifiers};
use text_input::secondary;
use ui::prelude::*;

use super::Sidebar;
use crate::machines::ThreadKey;

gpui::actions!(
    sidebar,
    [
        /// Opens the card above the open thread's.
        PreviousThread,
        /// Opens the card below the open thread's.
        NextThread,
    ]
);

/// Opens the card at this place in the sidebar, counting from 1 (⌘1–⌘9).
#[derive(Clone, Debug, PartialEq, Action)]
#[action(namespace = sidebar, no_json)]
pub struct OpenCard(pub usize);

/// How long ⌘ is held alone before the cards show their keys (t3code's
/// `THREAD_JUMP_HINT_SHOW_DELAY_MS`), so a quick shortcut never flashes them.
pub(crate) const JUMP_HINT_DELAY: Duration = Duration::from_millis(200);
/// How many cards have a key.
const JUMP_KEY_COUNT: usize = 9;

pub(super) fn bind_keys(cx: &mut App) {
    let context = Some(crate::shell::KEY_CONTEXT);
    cx.bind_keys([
        // t3code's desktop ctrl+tab and ctrl+shift+tab, which a terminal keeps as its own.
        // Bound before the brackets, so menus and the shortcut sheet still name those.
        KeyBinding::new("ctrl-shift-tab", PreviousThread, Some("Shell && !Terminal")),
        KeyBinding::new("ctrl-tab", NextThread, Some("Shell && !Terminal")),
        // t3code's mod+shift+[ and mod+shift+], which GPUI reads as the braces.
        KeyBinding::new(secondary!("{"), PreviousThread, context),
        KeyBinding::new(secondary!("}"), NextThread, context),
        KeyBinding::new(secondary!("1"), OpenCard(1), context),
        KeyBinding::new(secondary!("2"), OpenCard(2), context),
        KeyBinding::new(secondary!("3"), OpenCard(3), context),
        KeyBinding::new(secondary!("4"), OpenCard(4), context),
        KeyBinding::new(secondary!("5"), OpenCard(5), context),
        KeyBinding::new(secondary!("6"), OpenCard(6), context),
        KeyBinding::new(secondary!("7"), OpenCard(7), context),
        KeyBinding::new(secondary!("8"), OpenCard(8), context),
        KeyBinding::new(secondary!("9"), OpenCard(9), context),
    ]);
}

/// Which way ⌘⇧[ and ⌘⇧] (⌃⇧Tab and ⌃Tab) go along the cards.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direction {
    Previous,
    Next,
}

/// t3code's `resolveAdjacentThreadId`: the card before or after `current`, going round past
/// either end, and none when it's the only card. With no open card, the last card going up
/// and the first going down.
fn adjacent(
    cards: &[ThreadKey],
    current: Option<ThreadKey>,
    direction: Direction,
) -> Option<ThreadKey> {
    let index = current.and_then(|current| cards.iter().position(|card| *card == current));
    let Some(index) = index else {
        return match direction {
            Direction::Previous => cards.last().copied(),
            Direction::Next => cards.first().copied(),
        };
    };
    if cards.len() < 2 {
        return None;
    }
    let next = match direction {
        Direction::Previous => index.checked_sub(1).unwrap_or(cards.len() - 1),
        Direction::Next => (index + 1) % cards.len(),
    };
    cards.get(next).copied()
}

impl Sidebar {
    /// The card ⌘`place` opens, counting from 1.
    pub fn card_at(&self, place: usize, cx: &App) -> Option<ThreadKey> {
        let index = place.checked_sub(1)?;
        (index < JUMP_KEY_COUNT)
            .then(|| self.listed_cards(cx).get(index).copied())
            .flatten()
    }

    /// The card above or below the open thread's.
    pub fn adjacent_card(&self, direction: Direction, cx: &App) -> Option<ThreadKey> {
        adjacent(&self.listed_cards(cx), self.active_thread, direction)
    }

    /// The modifiers held changed. Once ⌘ alone has been held for [`JUMP_HINT_DELAY`] the
    /// cards show their keys, as t3code's modifier hold does, until it's let go or joined by
    /// another modifier. `can_show` is false where the keys don't open cards, or where holding
    /// a modifier is routine (a terminal), and the first `taken` keys do something else where
    /// the cursor is.
    pub fn modifiers_changed(
        &mut self,
        modifiers: Modifiers,
        can_show: bool,
        taken: usize,
        cx: &mut Context<Self>,
    ) {
        self.hide_jump_hints(cx);
        self.jump_keys_taken = taken;
        if can_show && modifiers == Modifiers::secondary_key(cx) {
            self._jump_hint_timer = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(JUMP_HINT_DELAY).await;
                this.update(cx, |this, cx| {
                    this.jump_hints_shown = true;
                    cx.notify();
                })
                .ok();
            }));
        }
    }

    /// Hides the keys, as when the window stops being the one typed in.
    pub fn hide_jump_hints(&mut self, cx: &mut Context<Self>) {
        self._jump_hint_timer = None;
        if self.jump_hints_shown {
            self.jump_hints_shown = false;
            cx.notify();
        }
    }

    /// Whether the cards show their keys.
    #[cfg(test)]
    pub fn shows_jump_hints(&self) -> bool {
        self.jump_hints_shown
    }

    /// The place, from 1, whose key a card shows while ⌘ is held.
    pub(super) fn jump_hint(&self, key: ThreadKey) -> Option<usize> {
        if !self.jump_hints_shown {
            return None;
        }
        self.jump_hint_cards
            .iter()
            .position(|card| *card == key)
            .map(|index| index + 1)
            .filter(|place| *place > self.jump_keys_taken)
    }

    /// Notes which cards show a key, from the rows about to be drawn.
    pub(super) fn set_jump_hint_cards(&mut self, cards: impl Iterator<Item = ThreadKey>) {
        self.jump_hint_cards = if self.jump_hints_shown {
            cards.take(JUMP_KEY_COUNT).collect()
        } else {
            Vec::new()
        };
    }
}

/// The key that opens the card at `place`. Looked up by its action it would be missing in the
/// message box, which binds the same keys for the favorites and passes on those it doesn't use.
fn jump_keystroke(place: usize, cx: &App) -> Option<KeybindingKeystroke> {
    let keymap = cx.key_bindings();
    let keymap = keymap.borrow();
    keymap
        .bindings_for_action(&OpenCard(place))
        .next_back()?
        .keystrokes()
        .first()
        .cloned()
}

/// A card's key, in place of the icons at its bottom right while ⌘ is held, as t3code's hint.
pub(super) fn render_jump_hint(place: usize, cx: &App) -> AnyElement {
    let colors = cx.theme().colors();
    h_flex()
        .debug_selector(move || format!("jump-hint-{place}"))
        .flex_none()
        .h_4()
        .px_1()
        .rounded_sm()
        .border_1()
        .border_color(colors.border_focused)
        .bg(colors.element_background)
        .children(jump_keystroke(place, cx).map(|keystroke| {
            ui::KeyBinding::from_keystrokes(Rc::from([keystroke]), false)
                .size(rems_from_px(11_f32))
                .color(Color::Default)
        }))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use projects::ThreadId;

    use super::{Direction, adjacent};
    use crate::machines::{MachineId, ThreadKey};

    fn key(id: u64) -> ThreadKey {
        ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(id),
        }
    }

    #[test]
    fn the_adjacent_card_goes_round_and_starts_at_one_without_an_open_card() {
        let cards = [key(1), key(2), key(3)];
        assert_eq!(
            adjacent(&cards, Some(key(2)), Direction::Previous),
            Some(key(1))
        );
        assert_eq!(
            adjacent(&cards, Some(key(2)), Direction::Next),
            Some(key(3))
        );
        // Past either end, round to the other.
        assert_eq!(
            adjacent(&cards, Some(key(1)), Direction::Previous),
            Some(key(3))
        );
        assert_eq!(
            adjacent(&cards, Some(key(3)), Direction::Next),
            Some(key(1))
        );
        // The only card, open: nowhere to go.
        assert_eq!(adjacent(&[key(1)], Some(key(1)), Direction::Next), None);
        assert_eq!(adjacent(&[key(1)], None, Direction::Next), Some(key(1)));
        // A draft or a shell is open: from the ends.
        assert_eq!(
            adjacent(&cards, Some(key(9)), Direction::Next),
            Some(key(1))
        );
        assert_eq!(adjacent(&cards, None, Direction::Previous), Some(key(3)));
        assert_eq!(adjacent(&[], None, Direction::Next), None);
    }
}
