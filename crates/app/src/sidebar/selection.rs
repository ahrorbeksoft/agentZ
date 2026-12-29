//! Several cards at once, as t3code's sidebar selection: ⌘-click adds or removes a card,
//! ⇧-click selects the cards between, and right-clicking a selected card opens the menu for all
//! of them, each entry counting the threads it acts on. Escape, opening a thread or finishing
//! an action clears it. The menu itself is in `selection_menu.rs`.

use gpui::{App, Context, Modifiers};

use super::Sidebar;
use crate::machines::ThreadKey;

/// The selected cards, in the order they were selected, and the card a ⇧-click selects from
/// (t3code's `threadSelectionStore`).
#[derive(Debug, Default, PartialEq)]
pub(super) struct CardSelection {
    keys: Vec<ThreadKey>,
    anchor: Option<ThreadKey>,
}

impl CardSelection {
    #[cfg(test)]
    pub(super) fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    pub(super) fn contains(&self, key: ThreadKey) -> bool {
        self.keys.contains(&key)
    }

    /// ⌘-click: adds or removes `key`. The open card looks selected already, so a new selection
    /// starts with it.
    pub(super) fn toggle(&mut self, key: ThreadKey, open: Option<ThreadKey>) {
        if self.keys.is_empty()
            && let Some(open) = open.filter(|open| *open != key)
        {
            self.keys = vec![open, key];
        } else if let Some(index) = self.keys.iter().position(|selected| *selected == key) {
            self.keys.remove(index);
        } else {
            self.keys.push(key);
        }
        if self.keys.contains(&key) {
            self.anchor = Some(key);
        } else if self.anchor == Some(key) {
            self.anchor = None;
        }
    }

    /// ⇧-click: adds the cards from the anchor (the open card, for a new selection) to `key`,
    /// in `ordered`, the cards' order.
    pub(super) fn select_range(
        &mut self,
        key: ThreadKey,
        ordered: &[ThreadKey],
        open: Option<ThreadKey>,
    ) {
        let anchor = if self.keys.is_empty() {
            open
        } else {
            self.anchor
        };
        let position = |key: ThreadKey| ordered.iter().position(|card| *card == key);
        let range = anchor.and_then(|anchor| Some((anchor, position(anchor)?, position(key)?)));
        let Some((anchor, from, to)) = range else {
            if !self.keys.contains(&key) {
                self.keys.push(key);
            }
            self.anchor = Some(key);
            return;
        };
        for card in &ordered[from.min(to)..=from.max(to)] {
            if !self.keys.contains(card) {
                self.keys.push(*card);
            }
        }
        self.anchor = Some(anchor);
    }

    /// Keeps the cards `is_listed` says are still in the list: one archived, snoozed or
    /// deleted, by the menu or elsewhere, is no longer selected.
    pub(super) fn retain(&mut self, is_listed: impl Fn(ThreadKey) -> bool) {
        self.keys.retain(|key| is_listed(*key));
        if self.anchor.is_some_and(|anchor| !is_listed(anchor)) {
            self.anchor = None;
        }
    }

    /// Whether there was anything to clear.
    pub(super) fn clear(&mut self) -> bool {
        let had_selection = !self.keys.is_empty() || self.anchor.is_some();
        *self = Self::default();
        had_selection
    }
}

impl Sidebar {
    /// A click on a card with ⌘ (Ctrl on Linux) or ⇧ selects rather than opens: true when it
    /// did.
    pub(super) fn select_card_on_click(
        &mut self,
        key: ThreadKey,
        modifiers: Modifiers,
        cx: &mut Context<Self>,
    ) -> bool {
        let is_toggle = modifiers.secondary(cx);
        if !is_toggle && !modifiers.shift {
            return false;
        }
        let cards = self.listed_cards(cx);
        // Only cards are selected: a shelf's row opens, as without a modifier.
        if !cards.contains(&key) {
            return false;
        }
        let open = self.active_thread.filter(|open| cards.contains(open));
        if is_toggle {
            self.selection.toggle(key, open);
        } else {
            self.selection.select_range(key, &cards, open);
        }
        self.hide_details(cx);
        cx.notify();
        true
    }

    /// Clears the selection: true when there was one, as Escape then does nothing else.
    pub fn clear_card_selection(&mut self, cx: &mut Context<Self>) -> bool {
        let cleared = self.selection.clear();
        if cleared {
            cx.notify();
        }
        cleared
    }

    #[cfg(test)]
    pub fn has_card_selection(&self) -> bool {
        !self.selection.is_empty()
    }

    pub(super) fn is_card_selected(&self, key: ThreadKey) -> bool {
        self.selection.contains(key)
    }

    /// The selected cards still in the list, in its order, when `key` is one of them: the
    /// threads its menu acts on.
    pub(super) fn selection_for_menu(&self, key: ThreadKey, cx: &App) -> Option<Vec<ThreadKey>> {
        if !self.selection.contains(key) {
            return None;
        }
        Some(
            self.listed_cards(cx)
                .into_iter()
                .filter(|card| self.selection.contains(*card))
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use projects::ThreadId;

    use super::CardSelection;
    use crate::machines::{MachineId, ThreadKey};

    fn key(id: u64) -> ThreadKey {
        ThreadKey {
            machine: MachineId::Local,
            thread: ThreadId(id),
        }
    }

    #[test]
    fn a_toggle_starts_from_the_open_card_and_removes_a_selected_one() {
        let mut selection = CardSelection::default();
        selection.toggle(key(3), Some(key(1)));
        assert_eq!(selection.keys, [key(1), key(3)]);
        selection.toggle(key(1), Some(key(1)));
        assert_eq!(selection.keys, [key(3)]);
        assert_eq!(selection.anchor, Some(key(3)));
        // The open card itself: just it.
        let mut selection = CardSelection::default();
        selection.toggle(key(1), Some(key(1)));
        assert_eq!(selection.keys, [key(1)]);
    }

    #[test]
    fn a_range_runs_from_the_anchor_or_the_open_card() {
        let ordered = [key(1), key(2), key(3), key(4), key(5)];
        let mut selection = CardSelection::default();
        selection.select_range(key(3), &ordered, Some(key(1)));
        assert_eq!(selection.keys, [key(1), key(2), key(3)]);
        assert_eq!(selection.anchor, Some(key(1)));

        let mut selection = CardSelection::default();
        selection.toggle(key(4), None);
        selection.select_range(key(2), &ordered, Some(key(1)));
        assert_eq!(selection.keys, [key(4), key(2), key(3)]);
        assert_eq!(selection.anchor, Some(key(4)));

        // No anchor and nothing open: just the card.
        let mut selection = CardSelection::default();
        selection.select_range(key(5), &ordered, None);
        assert_eq!(selection.keys, [key(5)]);
        assert!(selection.clear());
        assert!(!selection.clear());
    }
}
