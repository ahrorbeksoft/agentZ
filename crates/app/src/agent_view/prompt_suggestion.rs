//! The agent's prediction of the next prompt in the empty composer (`design/prompt-suggestions`,
//! t3code's `usePromptSuggestion.ts` and `composerCommandKey.ts`): it takes the placeholder's
//! place with an outlined `⇥ Tab` key after it (topic 1 A), and Tab, →, a click on it or on
//! its key put it in the composer, while Esc hides it until the next turn ends (topic 2).

use std::collections::HashMap;
use std::time::SystemTime;

use gpui::{App, Context, EntityId, Global, SharedString};

use super::AgentView;

/// The key drawn after the suggestion, as t3code's hint.
const HINT: &str = "⇥ Tab";

/// The suggestion Esc dismissed in each thread, with when the turn that brought it ended,
/// apart from the thread's view so it stays hidden once that's made anew (t3code keeps them by
/// run). A later turn's shows, in the same words too.
#[derive(Default)]
struct DismissedSuggestions(HashMap<EntityId, (SharedString, Option<SystemTime>)>);

impl Global for DismissedSuggestions {}

impl AgentView {
    /// The suggestion the composer offers: while the switch is on, the agent is idle and asks
    /// nothing, and the composer is empty and edits no message, as t3code offers one only
    /// where its default placeholder would show.
    pub(super) fn offered_prompt_suggestion(&self, cx: &App) -> Option<SharedString> {
        if !self.client.read(cx).prompt_suggestions() {
            return None;
        }
        let thread = self.thread.read(cx);
        let suggestion = thread.prompt_suggestion()?.clone();
        let offered = !thread.is_working()
            && thread.state.permission_requests.is_empty()
            && thread.elicitations().is_empty()
            && thread.pending_handoffs().is_empty()
            && self.editing.is_none()
            && !self.is_archived
            && self.composer.read(cx).text().is_empty()
            && self.takes_messages(cx)
            && !self.needs_login(cx);
        let dismissed = cx
            .try_global::<DismissedSuggestions>()
            .and_then(|dismissed| dismissed.0.get(&self.thread.entity_id()))
            .is_some_and(|(words, turn_ended_at)| {
                *words == suggestion && *turn_ended_at == self.last_turn_ended_at(cx)
            });
        (offered && !dismissed).then_some(suggestion)
    }

    /// Puts the offered suggestion in the composer, the cursor at its end. Whether there was
    /// one: with none, the key goes on to do what it does.
    pub(super) fn accept_prompt_suggestion(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(suggestion) = self.offered_prompt_suggestion(cx) else {
            return false;
        };
        self.composer
            .update(cx, |composer, cx| composer.set_text(suggestion, cx));
        cx.notify();
        true
    }

    /// Hides the offered suggestion until the agent's next turn brings another. Whether there
    /// was one.
    pub(super) fn dismiss_prompt_suggestion(&mut self, cx: &mut Context<Self>) -> bool {
        let Some(suggestion) = self.offered_prompt_suggestion(cx) else {
            return false;
        };
        let thread = self.thread.entity_id();
        let turn_ended_at = self.last_turn_ended_at(cx);
        cx.default_global::<DismissedSuggestions>()
            .0
            .insert(thread, (suggestion, turn_ended_at));
        cx.notify();
        true
    }

    /// When the thread's last finished turn ended, which tells it from the ones after it: how
    /// many there are doesn't, as the app holds only those of the entries it has loaded.
    pub(super) fn last_turn_ended_at(&self, cx: &App) -> Option<SystemTime> {
        self.thread.read(cx).state.finished_turns.last()?.ended_at
    }

    /// Shows the offered suggestion as the composer's placeholder, with its key, or the
    /// composer's own placeholder without one.
    pub(super) fn sync_prompt_suggestion(
        &mut self,
        placeholder: SharedString,
        cx: &mut Context<Self>,
    ) {
        // Touch has no Tab to accept the suggestion with: no keyboard hints (topic 16 B).
        let (placeholder, hint) = match self.offered_prompt_suggestion(cx) {
            Some(suggestion) if !self.touch_layout => (suggestion, Some(SharedString::from(HINT))),
            Some(suggestion) => (suggestion, None),
            None => (placeholder, None),
        };
        let composer = self.composer.read(cx);
        if composer.placeholder() == &placeholder && composer.placeholder_hint() == hint.as_ref() {
            return;
        }
        self.composer.update(cx, |composer, cx| {
            composer.set_placeholder(placeholder, cx);
            composer.set_placeholder_hint(hint, cx);
        });
    }
}
