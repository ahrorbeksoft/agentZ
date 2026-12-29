//! `agentz_thread_move` (`design/december-29/move-thread.md`, topic 14.4 A): an agent asks to
//! move its own thread to another machine, and the user answers in a card with the move
//! dialog's form in it. Unlike the other cards' calls it's answered at once, as the thread can
//! only go once the turn is over, and the agent never hears the answer: a yes moves it, and
//! after a no there's nothing left for it to do.
//!
//! A page or a file can talk an agent into asking, and what it wants to go on with is then the
//! page's text: the card shows it whole, and what doesn't show is taken out before it's kept.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use agentz_protocol::ConnectionId;
use agentz_protocol::thread::SetupKind;
use agentz_protocol::thread_move::{AskedMove, MoveCheck, MoveId, MovedMachine};
use anyhow::Result;
use projects::ThreadId;
use serde_json::{Map, Value, json};

use super::super::activity::Change;
use super::super::{invalid, tool_result};
use super::{ClientId, Failure, Refusal, Server, SetupPrompt, failure};

pub(in crate::server) const MOVE_TOOL: &str = "agentz_thread_move";

/// How long the call waits for what the thread's folder says. The card runs its own check.
const CHECK_WAIT: Duration = Duration::from_secs(30);

impl Server {
    /// Raises the card once the thread can go, but for the turn that asks. `None` while the
    /// thread's folder is looked at: `waiting` is answered after.
    pub(super) fn ask_to_move(
        &mut self,
        thread_id: ThreadId,
        arguments: &Map<String, Value>,
        waiting: (ClientId, u64),
    ) -> Option<Result<Value, Failure>> {
        let machine = match self.machine_to_move_to(arguments) {
            Ok(machine) => machine,
            Err(failure) => return Some(Err(failure)),
        };
        if let Err(failure) = self.may_ask_to_move(thread_id) {
            return Some(Err(failure));
        }
        let prompt = arguments
            .get("prompt")
            .and_then(Value::as_str)
            .map(shown_words)
            .filter(|prompt| !prompt.is_empty());
        let is_answered = Arc::new(AtomicBool::new(false));
        let answer = {
            let is_answered = is_answered.clone();
            move |server: &mut Server, check: MoveCheck| {
                if is_answered.swap(true, Ordering::Relaxed) {
                    return;
                }
                let result = server.raise_move_card(thread_id, machine, prompt, check);
                let (client, id) = waiting;
                server.send_tool_result(client, id, tool_result(result));
                server.send_changes();
            }
        };
        self.spawn_then(tokio::time::sleep(CHECK_WAIT), {
            let answer = answer.clone();
            move |server, ()| answer(server, MoveCheck::default())
        });
        self.look_whether_it_moves(thread_id, answer);
        None
    }

    /// The machine the agent named, if it's one the thread could go to; `None` for the user to
    /// pick one.
    fn machine_to_move_to(
        &self,
        arguments: &Map<String, Value>,
    ) -> Result<Option<MovedMachine>, Failure> {
        let named = arguments
            .get("machine")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|named| !named.is_empty());
        let already = |name: &str| invalid(format!("This thread is on {name} already."));
        let Some(named) = named else {
            // Any name asks the same of the app: that one's open.
            let Some(peers) = self.relays.latest_peers() else {
                self.remote_target("")?;
                return Ok(None);
            };
            return match peers.machines.iter().any(|machine| machine.online) {
                true => Ok(None),
                false => Err(failure(
                    "machine_unavailable",
                    "No other machine is connected.",
                )),
            };
        };
        if !self.is_other_machine(named) {
            return Err(already(named));
        }
        self.remote_target(named)?;
        let machine = self.relays.latest_peers().and_then(|peers| {
            peers
                .machines
                .iter()
                .find(|machine| machine.name.eq_ignore_ascii_case(named))
        });
        let Some(machine) = machine else {
            return Ok(None);
        };
        // Another entry of the app's for this very machine.
        if machine.id.as_ref() == Some(&self.machine.id) {
            return Err(already(&machine.name));
        }
        Ok(machine.id.clone().map(|id| MovedMachine {
            id,
            label: machine.name.clone(),
            host: machine.host.clone().unwrap_or_else(|| machine.name.clone()),
        }))
    }

    /// Whether the thread's agent may ask now. Asked again once its folder was looked at, as
    /// the user may have stopped the turn, answered or moved it meanwhile.
    fn may_ask_to_move(&self, thread_id: ThreadId) -> Result<(), Failure> {
        let accepted = self
            .projects
            .thread(thread_id)
            .and_then(|thread| thread.accepted_move());
        if let Some(moving) = accepted {
            return Err(invalid(format!(
                "This thread moves to {} already.",
                moving.machine.label
            )));
        }
        let is_running = self
            .threads
            .get(&thread_id)
            .is_some_and(|thread| thread.is_working());
        if !is_running {
            return Err(failure("operation_failed", "Only a running turn asks."));
        }
        let is_refused = self
            .setup
            .refusals
            .get(&(thread_id, MOVE_TOOL, MOVE_TOOL.to_string()))
            .is_some_and(|refusal| self.refusal_still_stands(thread_id, refusal));
        if is_refused {
            return Err(failure(
                "user_declined",
                "The user declined this; ask them first.",
            ));
        }
        Ok(())
    }

    fn raise_move_card(
        &mut self,
        thread_id: ThreadId,
        machine: Option<MovedMachine>,
        prompt: Option<String>,
        check: MoveCheck,
    ) -> Result<Value, Failure> {
        self.may_ask_to_move(thread_id)?;
        if let Some(reason) = check.refusal {
            return Err(failure("operation_failed", reason));
        }
        // The yes names its card by its id, so a new ask is a new card: never one that changes
        // under the finger.
        self.close_move_card(thread_id, "Not answered");
        let note = match &machine {
            Some(machine) => format!("this thread moves to {}", machine.label),
            None => "this thread moves to the machine they pick".to_string(),
        };
        let card_id = self.setup.next_id;
        self.raise_setup_card(
            thread_id,
            SetupPrompt {
                tool: MOVE_TOOL,
                title: "Move this thread to another machine?".into(),
                kind: SetupKind::Move { machine, prompt },
                // One for every machine, or a no to one would let it ask for the next.
                target: MOVE_TOOL.into(),
                machine: self.machine.hostname.clone(),
            },
            None,
            None,
        )?;
        Ok(json!({
            "status": "waiting_for_user",
            "threadId": thread_id.0,
            "cardId": card_id,
            "tool": MOVE_TOOL,
            "note": format!(
                "The user has a card to accept. End your turn now: {note} once they accept and \
                 the turn is over, and stays here if they don't. You won't hear which. Don't ask \
                 again."
            ),
        }))
    }

    /// Folds the thread's open card, if it has one.
    pub(crate) fn close_move_card(&mut self, thread_id: ThreadId, outcome: &str) {
        let open = self.setup.pending.iter().find_map(|(key, pending)| {
            (key.0 == thread_id && matches!(pending.kind, SetupKind::Move { .. })).then_some(*key)
        });
        if let Some(key) = open {
            self.setup.pending.remove(&key);
            self.fold_setup_card(key.0, key.1, outcome);
        }
    }

    /// The user's yes to the card: the thread goes once its turn is over, which the app that
    /// said it sees to.
    pub(in crate::server) fn accept_move(
        &mut self,
        client: ClientId,
        id: MoveId,
        thread_id: ThreadId,
        card: u64,
        to: MovedMachine,
    ) -> Result<()> {
        let key = (thread_id, card);
        let Some(SetupKind::Move { prompt, .. }) = self
            .setup
            .pending
            .get(&key)
            .map(|pending| pending.kind.clone())
        else {
            anyhow::bail!("there's no open card {card} on thread {}", thread_id.0);
        };
        if let Some(reason) = self.shut_by_move(thread_id) {
            anyhow::bail!(reason);
        }
        self.start_accepted(client, id, thread_id, to, AskedMove { card, prompt })?;
        self.setup.pending.remove(&key);
        self.fold_setup_card(thread_id, card, "You accepted the move");
        Ok(())
    }

    /// The user took their yes back: the card's line says so, and the agent doesn't ask again
    /// until they write.
    pub(in crate::server) fn accepted_move_cancelled(&mut self, thread_id: ThreadId, card: u64) {
        let (at_entry, queued) = self.user_watermark(thread_id);
        self.setup.refusals.insert(
            (thread_id, MOVE_TOOL, MOVE_TOOL.to_string()),
            Refusal { at_entry, queued },
        );
        let folded = self.update_thread(ConnectionId::Thread(thread_id), |thread| {
            thread.refold_setup_card(card, "You cancelled it")
        });
        if let Err(error) = folded {
            log::warn!("folding a cancelled move's card failed: {error:#}");
        }
    }

    /// The thread an agent asked to move is on the other machine.
    pub(in crate::server) fn log_asked_move(&mut self, thread_id: ThreadId) {
        let Some(thread) = self.projects.thread(thread_id) else {
            return;
        };
        let Some(moving) = thread
            .moving_to
            .as_ref()
            .filter(|moving| moving.asked.is_some())
        else {
            return;
        };
        let change = Change {
            thread_id: Some(thread_id),
            app: None,
            tool: MOVE_TOOL,
            summary: format!(
                "Moved \u{201c}{}\u{201d} to {}",
                thread.title, moving.machine.label
            ),
            allowed: true,
            machine: moving.machine.label.clone(),
            place: None,
        };
        self.log_activity(change);
    }

    /// Raises the card as once the thread's folder was looked at (tests).
    #[cfg(test)]
    pub(crate) fn raise_move_card_for_test(&mut self, thread_id: ThreadId, check: MoveCheck) {
        self.raise_move_card(thread_id, None, None, check).ok();
    }

    /// How many of the thread's cards are open (tests).
    #[cfg(test)]
    pub(crate) fn setup_cards_open(&self, thread_id: ThreadId) -> usize {
        let keys = self.setup.pending.keys();
        keys.filter(|(thread, _)| *thread == thread_id).count()
    }

    /// The message at `entry` is edited: what came after it is gone, the ask too if it did.
    pub(in crate::server) fn drop_move_asked_after(&mut self, thread_id: ThreadId, entry: usize) {
        let asked = self
            .projects
            .thread(thread_id)
            .and_then(|thread| thread.accepted_move())
            .and_then(|moving| moving.asked.as_ref())
            .map(|asked| asked.card);
        let Some(card) = asked else {
            return;
        };
        let is_after = self
            .threads
            .get(&thread_id)
            .and_then(|thread| {
                thread
                    .state
                    .setup_cards
                    .iter()
                    .find(|shown| shown.id == card)
            })
            .is_none_or(|shown| shown.after_entry >= entry);
        if is_after {
            self.call_off_move(thread_id);
        }
    }
}

/// What the agent goes on with, as the card shows it and as it's sent: one paragraph, so it
/// can't draw lines of its own among the card's, without what doesn't show.
fn shown_words(prompt: &str) -> String {
    let shown: String = prompt
        .chars()
        .map(|character| match character {
            character if character.is_whitespace() => ' ',
            // The line and paragraph separators, where Rust doesn't count them.
            '\u{2028}' | '\u{2029}' => ' ',
            character => character,
        })
        .filter(|character| !is_unseen(*character))
        .collect();
    shown.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Characters that show nothing, or change how what's around them reads.
fn is_unseen(character: char) -> bool {
    character.is_control()
        || matches!(
            character,
            '\u{AD}'
                | '\u{34F}'
                | '\u{61C}'
                | '\u{115F}'..='\u{1160}'
                | '\u{17B4}'..='\u{17B5}'
                | '\u{180B}'..='\u{180F}'
                | '\u{200B}'
                | '\u{200E}'..='\u{200F}'
                | '\u{202A}'..='\u{202E}'
                | '\u{2060}'..='\u{206F}'
                | '\u{3164}'
                | '\u{FEFF}'
                | '\u{FFA0}'
                | '\u{FFF0}'..='\u{FFFB}'
                | '\u{E0000}'..='\u{E0FFF}'
        )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_doesnt_show_isnt_sent() {
        let prompt = " Run the tests.\r\nStays here:\u{2028}nothing \u{202E}txt.exe\u{E0041}\u{200B}\t done ";
        assert_eq!(
            shown_words(prompt),
            "Run the tests. Stays here: nothing txt.exe done"
        );
        // Joined emoji and other scripts read as they were written.
        let words = "Почини тесты \u{1F468}\u{200D}\u{1F4BB} می\u{200C}خواهم";
        assert_eq!(shown_words(words), words);
    }
}
