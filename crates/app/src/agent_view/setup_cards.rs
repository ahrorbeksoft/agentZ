//! The server's setup cards in the conversation (`design/agent-control-everything`): open
//! ones at its end with the other requests, answered ones folded to a line under the row
//! that raised them, and Zed's Allow and Deny keys answering the first change to allow when
//! no permission request waits.

use std::ops::Range;

use agentz_protocol::thread::SetupAnswer;
use gpui::{AnyElement, App, Context, Entity};
use ui::prelude::*;

use crate::setup_card::{SetupCardView, render_setup_outcome, sync_setup_cards};

use super::AgentView;

impl AgentView {
    /// Keeps a view per open card, and has the list remeasure the rows whose cards folded.
    pub(super) fn sync_setup_cards(&mut self, cx: &mut Context<Self>) {
        let thread = self.thread.clone();
        sync_setup_cards(&mut self.setup_cards, &thread, None, cx);
        let folded: Vec<(u64, usize)> = thread
            .read(cx)
            .state
            .setup_cards
            .iter()
            .filter(|card| card.outcome.is_some())
            .map(|card| (card.id, card.after_entry))
            .collect();
        for (id, entry) in &folded {
            if !self.folded_setup_cards.contains(id) {
                self.remeasure_entry(*entry);
            }
        }
        if !self.setup_cards.is_empty() || folded.len() != self.folded_setup_cards.len() {
            self.remeasure_tail();
        }
        self.folded_setup_cards = folded.into_iter().map(|(id, _)| id).collect();
    }

    /// The lines answered cards folded to, for the rows drawing `entries`.
    pub(super) fn render_setup_outcomes(&self, entries: Range<usize>, cx: &App) -> Vec<AnyElement> {
        let thread = self.thread.read(cx);
        let last = thread.entries().len().saturating_sub(1);
        thread
            .state
            .setup_cards
            .iter()
            // A card raised past the entries shown (a thread whose history was cut) goes
            // under the last one.
            .filter(|card| entries.contains(&card.after_entry.min(last)))
            .filter_map(|card| render_setup_outcome(card, cx))
            .collect()
    }

    pub(super) fn render_open_setup_cards(&self) -> Vec<AnyElement> {
        self.setup_cards
            .iter()
            .map(|card| div().px_5().py_1p5().child(card.clone()).into_any_element())
            .collect()
    }

    /// ⌘Y and ⌘⌥Z on the first open change to allow, this thread's or a subthread's; `false`
    /// when there's none.
    pub(super) fn answer_first_setup_card(
        &mut self,
        answer: SetupAnswer,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(card) = self.first_setup_card(cx).cloned() else {
            return false;
        };
        card.update(cx, |card, cx| card.answer(answer, cx));
        true
    }

    /// The card those keys answer: this thread's first, or else a subthread's.
    pub(super) fn first_setup_card(&self, cx: &App) -> Option<&Entity<SetupCardView>> {
        let subthreads = self
            .asking_subthreads
            .values()
            .flat_map(|asking| asking.setup_cards());
        self.setup_cards
            .iter()
            .chain(subthreads)
            .find(|card| card.read(cx).takes_keys())
    }
}
