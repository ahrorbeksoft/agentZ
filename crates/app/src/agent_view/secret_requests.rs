//! Secret requests in the conversation (design/secrets): the cards of the thread's own pending
//! requests, the tool call's row hidden while its card waits, and the line under it once
//! answered (topic 5 B). Its subthreads' show here too (topic 12 B), with whatever else they
//! need (`subthread_requests.rs`).

use agentz_protocol::thread::ToolCall;
use gpui::{AnyElement, App, Context, EntityId, FocusHandle, Focusable, Window};
use ui::prelude::*;

use crate::secret_card::{render_secret_outcome, sync_secret_cards};

use super::AgentView;

impl AgentView {
    /// One card per pending secret request of this thread.
    pub(super) fn sync_secret_cards(&mut self, cx: &mut Context<Self>) {
        let thread = self.thread.clone();
        sync_secret_cards(&mut self.secret_cards, &thread, None, cx);
    }

    /// Gives the message editor the keys that a card of a question, a form or a secret had,
    /// this thread's or a subthread's, once the card goes: answered here, or withdrawn.
    pub(super) fn refocus_after_cards(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let subthreads = self.asking_subthreads.values();
        let questions = self
            .elicitation_cards
            .iter()
            .chain(subthreads.clone().flat_map(|asking| asking.questions()))
            .map(|card| (card.entity_id(), card.focus_handle(cx)));
        let secrets = self
            .secret_cards
            .iter()
            .chain(subthreads.flat_map(|asking| asking.secret_cards()))
            .map(|card| (card.entity_id(), card.focus_handle(cx)));
        let cards: Vec<(EntityId, FocusHandle)> = questions.chain(secrets).collect();
        let had_keys = self.card_with_keys.take();
        self.card_with_keys = cards
            .iter()
            .find(|(_, focus)| focus.contains_focused(window, cx))
            .map(|(card, _)| *card);
        if had_keys.is_some_and(|card| cards.iter().all(|(shown, _)| *shown != card)) {
            window.focus(&Focusable::focus_handle(self, cx), cx);
        }
    }

    /// The cards, after the permissions and elicitations at the conversation's end.
    pub(super) fn render_secret_cards(&self) -> Vec<AnyElement> {
        self.secret_cards
            .iter()
            .map(|card| div().px_5().py_1p5().child(card.clone()).into_any_element())
            .collect()
    }

    /// Whether a secret card waits here, for the waiting pill.
    pub(super) fn has_waiting_secret_card(&self, cx: &App) -> bool {
        self.secret_cards
            .iter()
            .any(|card| card.read(cx).is_waiting())
    }

    /// Whether a card here, a subthread's included, holds something typed and not saved, which
    /// only the view has: it's never kept as a draft is.
    pub(crate) fn has_typed_secret(&self, cx: &App) -> bool {
        self.secret_cards
            .iter()
            .chain(
                self.asking_subthreads
                    .values()
                    .flat_map(|asking| asking.secret_cards()),
            )
            .any(|card| card.read(cx).has_typed(cx))
    }

    /// Whether the tool call's card waits: its row hides meanwhile, as a question's does.
    pub(super) fn is_requesting_secret(&self, tool_call: &ToolCall, cx: &App) -> bool {
        self.secret_cards
            .iter()
            .any(|card| card.read(cx).asks_for(&tool_call.id))
    }

    /// How the tool call's secret request ended, under its row, with Delete Now while its
    /// file is kept.
    pub(super) fn render_secret_outcome(
        &self,
        index: usize,
        tool_call: &ToolCall,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let request = self
            .thread
            .read(cx)
            .secret_requests()
            .iter()
            .find(|request| request.tool_call_id.as_ref() == Some(&tool_call.id))?
            .clone();
        let thread = self.thread.downgrade();
        let id = request.id;
        render_secret_outcome(
            index,
            &request,
            crate::clock::now(),
            move |_, cx| {
                thread
                    .update(cx, |thread, cx| thread.delete_secret_files(id, cx).detach())
                    .ok();
            },
            cx,
        )
    }
}
