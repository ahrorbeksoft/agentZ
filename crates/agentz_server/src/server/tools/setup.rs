//! The setup cards an `Asks` catalog action raises for the user
//! (`design/agent-control-everything` §2): the call waits on the card up to `wait` (50 seconds,
//! under every agent's MCP timeout), then answers `waiting_for_user`; the card folds on the
//! first answer or `expiry` (24 hours), and the result reaches a caller that stopped waiting
//! as a task notice, which starts the thread's next turn. A declined action's tool and target
//! are refused until the thread's next real user message.

use std::time::{Duration, Instant, SystemTime};

use agentz_protocol::thread::{Entry, SetupAnswer, SetupCard, SetupKind, ThreadView};
use agentz_protocol::{ConnectionId, Response};
use collections::HashMap;
use projects::{ProjectStore, ThreadCreator, ThreadId};
use serde_json::{Value, json};

use super::{ClientId, Failure, Server, failure, tool_result};

pub(in crate::server) mod interactive;

/// What the action does with its result once it ran.
pub(in crate::server) type Finish = Box<dyn FnOnce(&mut Server, Result<Value, Failure>) + Send>;
/// Starts the action with its `Finish`, once the user allowed it.
pub(in crate::server) type Start = Box<dyn FnOnce(&mut Server, Finish) + Send>;
/// The call a card answers when it ends, if it still waits; once its wait is up, the thread
/// hears of the answer through a notice instead.
pub(in crate::server) type Waiting = Option<(ClientId, u64)>;

/// A card a call waits on, or that outlived its call.
pub(in crate::server) struct PendingSetup {
    /// The tool call still waiting on the card; taken when its wait is up.
    pub waiting: Waiting,
    /// What the card asks, for the waiting answer and the late wake.
    pub title: String,
    /// The card's kind, which its answers must fit.
    pub kind: SetupKind,
    /// What a declined retry of the same action is refused by.
    pub tool: &'static str,
    pub target: String,
    /// The action to run once allowed, taken on the first answer; `None` for the
    /// interactive kinds, whose answers run their steps (`setup/interactive.rs`).
    pub start: Option<Start>,
    /// The login session a `Login` card opened on Sign In, removed with the card.
    pub login_session: Option<u64>,
    /// The pairing a `Pairing` card started, cancelled when it's denied.
    pub pairing: Option<u64>,
    pub wait_deadline: Instant,
    pub expire_deadline: Instant,
}

/// A declined action's refusal, which stands until the thread's next real user message: the
/// newest user entry and the queue's length then.
struct Refusal {
    at_entry: Option<usize>,
    queued: usize,
}

/// The cards open and the declines they still refuse.
pub(in crate::server) struct SetupState {
    pub pending: HashMap<(ThreadId, u64), PendingSetup>,
    refusals: HashMap<(ThreadId, &'static str, String), Refusal>,
    next_id: u64,
    /// How long a call waits on its card, then how long the card lives; both shortened in
    /// tests.
    wait: Duration,
    expiry: Duration,
}

const SETUP_WAIT: Duration = Duration::from_secs(50);
const SETUP_EXPIRY: Duration = Duration::from_secs(24 * 60 * 60);

impl Default for SetupState {
    fn default() -> Self {
        Self {
            pending: HashMap::default(),
            refusals: HashMap::default(),
            next_id: 1,
            wait: SETUP_WAIT,
            expiry: SETUP_EXPIRY,
        }
    }
}

/// What a setup card asks: its kind, what a decline refuses again (`tool` + `target`), and
/// the machine it names.
pub(in crate::server) struct SetupPrompt {
    pub tool: &'static str,
    /// The title the card opens with (the activity's summary).
    pub title: String,
    pub kind: SetupKind,
    /// The stable target a declined retry is refused by.
    pub target: String,
    /// The machine the card acts on, shown when it isn't this one.
    pub machine: String,
}

impl Server {
    /// Raises the card an `Asks` action waits on — `prompt` already spelled out by the
    /// action — refused when the user already declined this tool on this target and hasn't
    /// had a real say since. An open card for the same ask isn't raised again: the caller
    /// waiting on the duplicate hears it's `waiting_for_user` on the card already up.
    /// `start` is `None` for the interactive kinds, which their answers drive. Answers the
    /// card's id.
    pub(in crate::server) fn raise_setup_card(
        &mut self,
        thread_id: ThreadId,
        prompt: SetupPrompt,
        start: Option<Start>,
        waiting: Waiting,
    ) -> Result<u64, Failure> {
        let tool = prompt.tool;
        let title = prompt.title.clone();
        let target = prompt.target.clone();
        let kind = prompt.kind.clone();
        let duplicate = self.setup.pending.iter().find_map(|(key, pending)| {
            (key.0 == thread_id && pending.tool == tool && pending.target == target)
                .then_some(key.1)
        });
        if let (Some((client, call)), Some(card_id)) = (waiting, duplicate) {
            // The ask is already up; a second call waits on it rather than raising another.
            self.send_tool_result(
                client,
                call,
                tool_result(Ok(json!({
                    "status": "waiting_for_user",
                    "threadId": thread_id.0,
                    "cardId": card_id,
                    "tool": tool,
                }))),
            );
            return Ok(card_id);
        }
        if let Some(refusal) = self.setup.refusals.get(&(thread_id, tool, target.clone()))
            && self.refusal_still_stands(thread_id, refusal)
        {
            return Err(failure(
                "user_declined",
                "The user declined this; ask them first.",
            ));
        }
        let id = self.setup.next_id;
        self.setup.next_id += 1;
        let thread = self.threads.get(&thread_id);
        let card = SetupCard {
            id,
            after_entry: thread.map_or(0, |thread| thread.entries.len().saturating_sub(1)),
            machine: prompt.machine.clone(),
            because: thread
                .and_then(|thread| latest_user_message(thread))
                .map(|(_, text)| first_line(&text))
                .unwrap_or_default(),
            raised_at: SystemTime::now(),
            kind,
            outcome: None,
        };
        let kind = card.kind.clone();
        self.update_thread(ConnectionId::Thread(thread_id), |thread| {
            thread.raise_setup_card(card)
        })
        .map_err(|error| failure("orchestration_error", format!("{error:#}")))?;
        let now = Instant::now();
        self.setup.pending.insert(
            (thread_id, id),
            PendingSetup {
                waiting,
                title,
                kind,
                tool,
                target,
                start,
                login_session: None,
                pairing: None,
                wait_deadline: now + self.setup.wait,
                expire_deadline: now + self.setup.expiry,
            },
        );
        self.wake_at(now + self.setup.wait);
        self.wake_at(now + self.setup.expiry);
        Ok(id)
    }

    /// The user's answer to a card — only an app client gives one, the others have no user
    /// to ask: the first one wins; a later one, or one that doesn't fit the card's kind, is
    /// an error. `Allow` runs the action; the declines fold the card and refuse a retry
    /// until the user's next real message.
    pub(in crate::server) fn answer_setup_card(
        &mut self,
        client: ClientId,
        thread_id: ThreadId,
        card_id: u64,
        answer: SetupAnswer,
    ) -> anyhow::Result<Response> {
        if !self.client_is_app(client) {
            anyhow::bail!("only the app answers setup cards");
        }
        let key = (thread_id, card_id);
        let Some(kind) = self
            .setup
            .pending
            .get(&key)
            .map(|pending| pending.kind.clone())
        else {
            anyhow::bail!("there's no open card {card_id} on thread {}", thread_id.0);
        };
        let fits = match &kind {
            SetupKind::Confirm {
                can_always_allow, ..
            } => {
                matches!(
                    answer,
                    SetupAnswer::Allow
                        | SetupAnswer::Deny
                        | SetupAnswer::NotNow
                        | SetupAnswer::Cancel
                ) || (*can_always_allow && answer == SetupAnswer::AlwaysAllow)
            }
            SetupKind::Login { .. } => matches!(
                answer,
                SetupAnswer::SignIn
                    | SetupAnswer::NotNow
                    | SetupAnswer::Cancel
                    | SetupAnswer::Deny
                    | SetupAnswer::TryAgain
            ),
            SetupKind::McpSignIn { .. } => matches!(
                answer,
                SetupAnswer::SignIn | SetupAnswer::Cancel | SetupAnswer::TryAgain
            ),
            SetupKind::Pairing { .. } => matches!(
                answer,
                SetupAnswer::Allow | SetupAnswer::Deny | SetupAnswer::Cancel
            ),
        };
        anyhow::ensure!(fits, "that answer doesn't fit this card");
        // Interactive kinds keep their card while their step runs: their answers go through
        // the interactive flow, which may keep the card open for a retry.
        if !matches!(kind, SetupKind::Confirm { .. }) {
            return interactive::answer_interactive(self, key, answer);
        }
        let Some(pending) = self.setup.pending.remove(&key) else {
            anyhow::bail!("card {card_id} was answered meanwhile");
        };
        match answer {
            SetupAnswer::Allow | SetupAnswer::AlwaysAllow => {
                if answer == SetupAnswer::AlwaysAllow {
                    // The card is already taken off: a list that can't be kept still lets
                    // this change run, as Allow does, rather than leave the call waiting.
                    match self.always_allow_tool(pending.tool) {
                        Ok(()) => {
                            self.fold_setup_card(thread_id, card_id, "You allowed it from now on")
                        }
                        Err(error) => {
                            log::error!("keeping {} always allowed: {error:#}", pending.tool);
                            self.fold_setup_card(thread_id, card_id, "You allowed it");
                        }
                    }
                } else {
                    self.fold_setup_card(thread_id, card_id, "You allowed it");
                }
                let title = pending.title;
                let waiting = pending.waiting;
                let Some(start) = pending.start else {
                    anyhow::bail!("the card's action is gone");
                };
                start(
                    self,
                    Box::new(move |server, result| {
                        server.finish_setup(thread_id, waiting, title, result);
                    }),
                );
            }
            answer => {
                let outcome = match answer {
                    SetupAnswer::Deny => "You denied it",
                    SetupAnswer::NotNow => "You chose Not Now",
                    SetupAnswer::Cancel => "You cancelled it",
                    _ => anyhow::bail!("that answer doesn't fit this card"),
                };
                self.fold_setup_card(thread_id, card_id, outcome);
                let (at_entry, queued) = self.user_watermark(thread_id);
                self.setup.refusals.insert(
                    (thread_id, pending.tool, pending.target),
                    Refusal { at_entry, queued },
                );
                self.finish_setup(
                    thread_id,
                    pending.waiting,
                    pending.title,
                    Err(failure(
                        "user_declined",
                        "The user declined this; ask them first.",
                    )),
                );
            }
        }
        Ok(Response::Ok)
    }

    /// Cards whose calls stopped waiting answer `waiting_for_user` now; cards past `expiry`
    /// fold to "Not answered" and their threads hear of it. `Login` cards' sessions are
    /// checked meanwhile: one that logged in folds the card to who it logged in as.
    pub(in crate::server) fn check_setup_cards(&mut self) {
        self.drop_hidden_setup_cards();
        let now = Instant::now();
        let mut timed_out = Vec::new();
        let mut expired = Vec::new();
        for (&(thread_id, card_id), pending) in &mut self.setup.pending {
            if now >= pending.wait_deadline
                && let Some((client, id)) = pending.waiting.take()
            {
                timed_out.push((client, id, thread_id, card_id, pending.tool));
            }
            if now >= pending.expire_deadline {
                expired.push((thread_id, card_id));
            }
        }
        interactive::check_login_sessions(self);
        for (client, id, thread_id, card_id, tool) in timed_out {
            self.send_tool_result(
                client,
                id,
                tool_result(Ok(json!({
                    "status": "waiting_for_user",
                    "threadId": thread_id.0,
                    "cardId": card_id,
                    "tool": tool,
                }))),
            );
        }
        for key in expired {
            let Some(pending) = self.setup.pending.remove(&key) else {
                continue;
            };
            interactive::drop_session(self, &pending);
            self.fold_setup_card(key.0, key.1, "Not answered");
            self.finish_setup(
                key.0,
                pending.waiting,
                pending.title,
                Err(failure("orchestration_error", "The card wasn't answered.")),
            );
        }
    }

    /// Drops the cards nobody can answer any more: their thread's agent started over without
    /// them (an edited message, another agent, a move to a worktree), or the thread was archived
    /// or deleted. What they ask doesn't run, and the thread isn't told: that would start a turn
    /// in one put away, and asked again, the agent gets a card the user sees.
    fn drop_hidden_setup_cards(&mut self) {
        let hidden: Vec<(ThreadId, u64)> = self
            .setup
            .pending
            .keys()
            .copied()
            .filter(|(thread_id, card_id)| {
                is_put_away(&self.projects, *thread_id)
                    || self.threads.get(thread_id).is_none_or(|thread| {
                        !thread
                            .state
                            .setup_cards
                            .iter()
                            .any(|card| card.id == *card_id && card.outcome.is_none())
                    })
            })
            .collect();
        for key in hidden {
            let Some(pending) = self.setup.pending.remove(&key) else {
                continue;
            };
            interactive::drop_session(self, &pending);
            let (thread_id, card_id) = key;
            if let Some(thread) = self.threads.get_mut(&thread_id)
                && thread.answer_setup_card(card_id, "Not answered")
            {
                self.changed_connections
                    .insert(ConnectionId::Thread(thread_id));
            }
            if let Some((client, call)) = pending.waiting {
                self.send_tool_result(
                    client,
                    call,
                    tool_result(Err(failure(
                        "orchestration_error",
                        "The card was closed before it was answered.",
                    ))),
                );
            }
        }
    }

    /// The card's result reaches the caller still waiting, or the thread as a task notice —
    /// which starts its next turn — once the call's wait ended or the caller went away. The
    /// send_changes of the batch this runs in delivers what changed, so this can't call it
    /// (it's called from `check_setup_cards`, inside one).
    pub(in crate::server) fn finish_setup(
        &mut self,
        thread_id: ThreadId,
        waiting: Option<(ClientId, u64)>,
        title: String,
        result: Result<Value, Failure>,
    ) {
        if let Some((client, id)) = waiting
            && self.clients.contains_key(&client)
        {
            self.send_tool_result(client, id, tool_result(result));
            return;
        }
        let text = match &result {
            Ok(value) => {
                let (value, _) = super::truncate(&value.to_string(), 500);
                format!(
                    "The card you were waiting on — {title} — was answered, and it ran: {value}"
                )
            }
            Err(failure) => {
                format!(
                    "The card you were waiting on — {title} — was answered: {}",
                    failure.message
                )
            }
        };
        self.wake_setup_thread(thread_id, text);
    }

    /// Folds the card to `outcome`, starting the thread if it has to.
    pub(in crate::server) fn fold_setup_card(
        &mut self,
        thread_id: ThreadId,
        card_id: u64,
        outcome: &str,
    ) {
        if let Err(error) = self.update_thread(ConnectionId::Thread(thread_id), |thread| {
            thread.answer_setup_card(card_id, outcome)
        }) {
            log::warn!("folding an answered setup card failed: {error:#}");
        }
    }

    /// Tells the thread of a card's late answer in the user's place, marked as a task notice.
    pub(in crate::server) fn wake_setup_thread(&mut self, thread_id: ThreadId, text: String) {
        if !self.threads.contains_key(&thread_id)
            && let Err(error) = self.start(thread_id)
        {
            log::warn!(
                "waking the thread of an answered card failed: {}",
                error.message
            );
            return;
        }
        self.leave_dead_connection(thread_id);
        if let Some(thread) = self.threads.get_mut(&thread_id) {
            thread.send_task_notice(text, ThreadCreator::Server, Vec::new());
            self.thread_changed(ConnectionId::Thread(thread_id));
        }
    }

    /// Whether the decline still stands: no real user message arrived since (a new entry, or
    /// one queued).
    fn refusal_still_stands(&self, thread_id: ThreadId, refusal: &Refusal) -> bool {
        let (entry, queued) = self.user_watermark(thread_id);
        entry <= refusal.at_entry && queued <= refusal.queued
    }

    /// Marks `tool` on `target` declined until the user's next real message — the interactive
    /// flows' declines refuse the same way a Confirm's do.
    pub(in crate::server) fn refuse_again(&mut self, pending: &PendingSetup, thread_id: ThreadId) {
        let (at_entry, queued) = self.user_watermark(thread_id);
        self.setup.refusals.insert(
            (thread_id, pending.tool, pending.target.clone()),
            Refusal { at_entry, queued },
        );
    }

    /// The newest real user message's index and the queue's length.
    fn user_watermark(&self, thread_id: ThreadId) -> (Option<usize>, usize) {
        self.threads.get(&thread_id).map_or((None, 0), |thread| {
            (
                latest_user_message(thread).map(|(index, _)| index),
                thread.state.queued_messages.len(),
            )
        })
    }

    /// How long a call waits on a card before it answers `waiting_for_user`, a secret's
    /// (`secret_requests.rs`) as well.
    pub(super) fn card_wait(&self) -> Duration {
        self.setup.wait
    }

    /// The setup timing tests shorten.
    #[cfg(test)]
    pub(crate) fn set_setup_times(&mut self, wait: Duration, expiry: Duration) {
        self.setup.wait = wait;
        self.setup.expiry = expiry;
    }

    /// How many login sessions are open, for tests of the cards that own them.
    #[cfg(test)]
    pub(crate) fn login_session_count(&self) -> usize {
        self.login_sessions.len()
    }

    /// The credential a thread's agent holds, for tests calling as it.
    #[cfg(test)]
    pub(crate) fn tool_token(&self, thread_id: ThreadId) -> Option<String> {
        self.tool_sessions
            .iter()
            .find(|(_, thread)| **thread == thread_id)
            .map(|(token, _)| token.clone())
    }
}

/// Whether the thread was archived or deleted, or is under one that was: the user doesn't see
/// it, and nothing of it waits for them.
pub(super) fn is_put_away(projects: &ProjectStore, mut thread_id: ThreadId) -> bool {
    loop {
        let Some(thread) = projects.thread(thread_id) else {
            return true;
        };
        if thread.archived_at.is_some() {
            return true;
        }
        match thread.parent() {
            Some(parent) => thread_id = parent,
            None => return false,
        }
    }
}

/// The newest message that is truly the user's: not an agent's prompt and not a task notice.
fn latest_user_message(view: &ThreadView) -> Option<(usize, String)> {
    view.entries
        .iter()
        .enumerate()
        .rev()
        .find_map(|(index, entry)| match entry {
            Entry::UserMessage(text)
                if view.prompt_sender(index).is_none() && !view.is_task_notice(index) =>
            {
                Some((index, text.to_string()))
            }
            _ => None,
        })
}

/// The card's "You asked: …": the message's first line, cut short.
fn first_line(text: &str) -> String {
    let line = text.lines().next().unwrap_or_default();
    super::truncate(line, 200).0
}
