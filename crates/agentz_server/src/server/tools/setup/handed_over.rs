//! The setup cards of the threads another server handed over: what an open one would do is a
//! closure that stayed there, so its card folds unanswered and the agent hears of it.

use agent_thread::AgentThread;
use agentz_protocol::thread::SetupKind;
use projects::ThreadId;

use super::Server;

impl Server {
    /// Folds the cards of a thread the server before handed over that are still open: what
    /// they'd do stayed in that server, so no answer could reach it. New cards are numbered
    /// after all of the thread's, as a card is found by its number.
    pub(in crate::server) fn adopt_setup_cards(
        &mut self,
        thread_id: ThreadId,
        thread: &mut AgentThread,
    ) {
        let mut open = Vec::new();
        for card in &thread.state.setup_cards {
            self.setup.next_id = self.setup.next_id.max(card.id + 1);
            if card.outcome.is_none() {
                open.push((card.id, card_title(&card.kind)));
            }
        }
        for (card_id, title) in open {
            thread.answer_setup_card(card_id, "Not answered");
            self.setup.unanswered.push((thread_id, title));
        }
    }

    /// Tells the agents whose cards [`Server::adopt_setup_cards`] folded, as an expired card
    /// does. One in a turn isn't told: a call that waited on the card asks anew by itself.
    pub(in crate::server) fn tell_of_unanswered_cards(&mut self) {
        for (thread_id, title) in std::mem::take(&mut self.setup.unanswered) {
            let is_idle = self
                .threads
                .get(&thread_id)
                .is_some_and(|thread| !thread.is_working());
            let is_archived = self
                .projects
                .thread(thread_id)
                .is_none_or(|thread| thread.archived_at.is_some());
            if is_idle && !is_archived {
                self.wake_setup_thread(
                    thread_id,
                    format!(
                        "The card you were waiting on — {title} — closed unanswered as agentZ's \
                         server updated. Ask again if it's still needed."
                    ),
                );
            }
        }
    }
}

/// What a card asks, from the card alone.
fn card_title(kind: &SetupKind) -> String {
    match kind {
        SetupKind::Confirm { title, .. } => title.clone(),
        SetupKind::Login { name, .. } => format!("Sign in to {name} here?"),
        SetupKind::McpSignIn { server, .. } => format!("{server} needs you to sign in"),
        SetupKind::Pairing { browsers: true, .. } => "Pair a browser?".to_string(),
        SetupKind::Pairing {
            browsers: false, ..
        } => "Pair a device?".to_string(),
    }
}
