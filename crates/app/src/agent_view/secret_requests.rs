//! Secret requests in the conversation (design/secrets): the cards of the thread's own pending
//! requests and its subthreads' (topic 12 B, as their permissions show here), the tool call's
//! row hidden while its card waits, and the line under it once answered (topic 5 B). The
//! subthreads' questions are kept with their cards, which open under their lines
//! (`subthread_card.rs`).

use agentz_protocol::thread::ToolCall;
use gpui::{AnyElement, App, Context, Entity, Subscription};
use projects::ThreadId;
use ui::prelude::*;

use crate::elicitation_card::{ElicitationCard, sync_elicitation_cards};
use crate::secret_card::{SecretCard, render_secret_outcome, sync_secret_cards};
use crate::thread_entity::AgentThread;

use super::AgentView;

/// A subthread whose secret requests and questions are answered here too.
pub(super) struct SecretSubthread {
    thread: Entity<AgentThread>,
    cards: Vec<Entity<SecretCard>>,
    questions: Vec<Entity<ElicitationCard>>,
    _subscription: Subscription,
}

impl AgentView {
    /// One card per pending secret request of this thread.
    pub(super) fn sync_secret_cards(&mut self, cx: &mut Context<Self>) {
        let thread = self.thread.clone();
        sync_secret_cards(&mut self.secret_cards, &thread, None, cx);
    }

    /// Follows the subthreads that wait on the user for input, whose secret requests show here
    /// headed by the subthread's title, and stops following those that no longer wait. A
    /// task delegated to another machine asks there.
    pub(super) fn sync_secret_subthreads(&mut self, cx: &mut Context<Self>) {
        let store = self.store.clone();
        let asking: Vec<ThreadId> = store
            .read(cx)
            .thread_and_subthreads(self.thread_id)
            .into_iter()
            .skip(1)
            .filter(|thread_id| store.read(cx).is_thread_awaiting_input(*thread_id))
            .collect();
        self.secret_subthreads
            .retain(|thread_id, _| asking.contains(thread_id));
        self.answering_subthreads
            .retain(|thread_id| asking.contains(thread_id));
        for thread_id in asking {
            if !self.secret_subthreads.contains_key(&thread_id) {
                let Some(subthread) = store.read(cx).thread(thread_id) else {
                    continue;
                };
                let (client, working_thread) = self.working_thread(subthread, cx);
                let thread = AgentThread::shared(&client, working_thread, cx);
                let subscription = cx.observe(&thread, move |this, _, cx| {
                    this.sync_subthread_secret_cards(thread_id, cx);
                    cx.notify();
                });
                self.secret_subthreads.insert(
                    thread_id,
                    SecretSubthread {
                        thread,
                        cards: Vec::new(),
                        questions: Vec::new(),
                        _subscription: subscription,
                    },
                );
            }
            // Its title may have changed.
            self.sync_subthread_secret_cards(thread_id, cx);
        }
    }

    fn sync_subthread_secret_cards(&mut self, thread_id: ThreadId, cx: &mut Context<Self>) {
        let title = self
            .store
            .read(cx)
            .thread(thread_id)
            .map(|thread| thread.title.clone())
            .unwrap_or_default();
        let Some(subthread) = self.secret_subthreads.get_mut(&thread_id) else {
            return;
        };
        sync_secret_cards(
            &mut subthread.cards,
            &subthread.thread,
            Some(title.into()),
            cx,
        );
        sync_elicitation_cards(&mut subthread.questions, &subthread.thread, cx);
        if self.subthread_question(thread_id, cx).is_none() {
            self.answering_subthreads.remove(&thread_id);
        }
        if let Some(entry) = self.subthread_card_entry(thread_id, cx) {
            self.remeasure_entry(entry);
        }
    }

    /// The question the subthread's agent waits for an answer to.
    pub(super) fn subthread_question(
        &self,
        thread_id: ThreadId,
        cx: &App,
    ) -> Option<Entity<ElicitationCard>> {
        self.secret_subthreads
            .get(&thread_id)?
            .questions
            .iter()
            .find(|card| card.read(cx).is_waiting() && !card.read(cx).is_for_request())
            .cloned()
    }

    /// The subthreads that wait for an answer to a question.
    pub(super) fn questioning_subthreads<'a>(
        &'a self,
        cx: &'a App,
    ) -> impl Iterator<Item = ThreadId> + 'a {
        self.secret_subthreads
            .keys()
            .copied()
            .filter(|thread_id| self.subthread_question(*thread_id, cx).is_some())
    }

    /// The cards waiting here: this thread's, then its subthreads' in their order.
    fn waiting_secret_cards(&self) -> Vec<Entity<SecretCard>> {
        let mut subthreads: Vec<(&ThreadId, &SecretSubthread)> =
            self.secret_subthreads.iter().collect();
        subthreads.sort_by_key(|(thread_id, _)| **thread_id);
        self.secret_cards
            .iter()
            .chain(
                subthreads
                    .into_iter()
                    .flat_map(|(_, subthread)| &subthread.cards),
            )
            .cloned()
            .collect()
    }

    /// The cards, after the permissions and elicitations at the conversation's end.
    pub(super) fn render_secret_cards(&self) -> Vec<AnyElement> {
        self.waiting_secret_cards()
            .into_iter()
            .map(|card| div().px_5().py_1p5().child(card).into_any_element())
            .collect()
    }

    /// Whether a secret card waits here, for the waiting pill.
    pub(super) fn has_waiting_secret_card(&self, cx: &App) -> bool {
        self.waiting_secret_cards()
            .iter()
            .any(|card| card.read(cx).is_waiting())
    }

    /// Whether a card here holds something typed and not saved, which only the view has: it's
    /// never kept as a draft is.
    pub(crate) fn has_typed_secret(&self, cx: &App) -> bool {
        self.waiting_secret_cards()
            .iter()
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
