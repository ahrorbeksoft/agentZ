//! Turns that failed: what went wrong, worked out from the agent's error, kept in the turn's
//! record for the conversation and named in the thread's state (`design/small-and-wide`,
//! topics 36 D and 37 A).

use agentz_protocol::thread::{Entry, FailedMessage, FailedTurn, TurnOutcome};
use projects::TurnFailure;

use crate::{AgentThread, QUOTA_EXCEEDED, error_message};

impl AgentThread {
    /// The turn failed: its record says with what once it ends, which it may have already.
    pub(crate) fn turn_fails(&mut self, failure: FailedTurn) {
        if self.is_working() {
            self.turn_outcome = TurnOutcome::Failed;
            self.turn_failure = Some(failure);
            return;
        }
        let entries = self.view.entries.len();
        if let Some(turn) = self
            .view
            .state
            .finished_turns
            .last_mut()
            .filter(|turn| turn.entries_end == entries)
        {
            turn.outcome = TurnOutcome::Failed;
            turn.failure = Some(failure);
            self.conversation_revision += 1;
        }
    }

    /// A Retry worked: what its message's earlier tries failed with is over, and their boxes
    /// go from the conversation (the user's word of December 22, 2026).
    pub(crate) fn forget_retried_failures(&mut self) {
        let message = (0..self.view.entries.len()).rev().find(|index| {
            matches!(self.view.entries[*index], Entry::UserMessage(_))
                && !self.view.is_steered_message(*index)
        });
        for turn in self.view.state.finished_turns.iter_mut().rev() {
            if message.is_some_and(|message| turn.entries_end <= message) {
                break;
            }
            turn.failure = None;
        }
    }

    /// Why the thread waits for the user's Retry or next message, once its turn is over: its
    /// last turn failed, or the message didn't get to one.
    pub fn failure(&self) -> Option<TurnFailure> {
        match self.view.state.failed_message {
            Some(FailedMessage::NeedsLogin) => return Some(TurnFailure::LoginNeeded),
            Some(FailedMessage::LostHistory) => return Some(TurnFailure::NotSent),
            Some(FailedMessage::TurnFailed) | None => {}
        }
        let failure = self.view.state.finished_turns.last()?.failure.as_ref()?;
        Some(failure.kind)
    }

    /// The read of the account after the turn failed found a limit used up: that's what
    /// stopped it, however the agent worded it. Whether the turn failed and said otherwise.
    pub fn failed_at_limit(&mut self) -> bool {
        if self.view.state.turn_error.is_none() || self.view.state.verification_url.is_some() {
            return false;
        }
        let Some(failure) = self
            .view
            .state
            .finished_turns
            .last_mut()
            .and_then(|turn| turn.failure.as_mut())
            .filter(|failure| failure.kind != TurnFailure::LimitReached)
        else {
            return false;
        };
        failure.kind = TurnFailure::LimitReached;
        self.conversation_revision += 1;
        true
    }
}

/// What the agent's error to a prompt was about.
pub(crate) fn failed_turn(error: &agent_client_protocol::Error) -> FailedTurn {
    let message = error_message(error);
    let kind = if i32::from(error.code) == QUOTA_EXCEEDED {
        TurnFailure::LimitReached
    } else {
        failure_in_words(&message)
    };
    FailedTurn {
        kind,
        message,
        verification_url: None,
    }
}

/// What an error's text is about, by the words agents, their vendors' APIs and the network
/// libraries under them use. ACP has a code only for a quota.
pub(crate) fn failure_in_words(message: &str) -> TurnFailure {
    let message = message.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| message.contains(word));
    // An HTTP status, not part of a longer number.
    let has_status = |statuses: &[&str]| {
        message
            .split(|character: char| !character.is_ascii_alphanumeric())
            .any(|word| statuses.contains(&word))
    };
    if has(&[
        "usage limit",
        "usage_limit",
        "rate limit",
        "rate-limit",
        "rate_limit",
        "session limit",
        "weekly limit",
        "spending limit",
        "spend limit",
        "hit your limit",
        "quota",
        "resource_exhausted",
        "too many requests",
        "credit balance",
        "out of credits",
    ]) || has_status(&["429"])
    {
        return TurnFailure::LimitReached;
    }
    if has(&[
        "authentication",
        "unauthorized",
        "unauthenticated",
        "invalid api key",
        "invalid x-api-key",
        "not logged in",
        "please run /login",
        "token has expired",
        "token expired",
    ]) || has_status(&["401"])
    {
        return TurnFailure::LoginNeeded;
    }
    // The connection to the agent closed over the prompt, in the ACP crate's words.
    if has(&["` never received"]) {
        return TurnFailure::AgentStopped;
    }
    if has(&[
        "overloaded",
        "service unavailable",
        "temporarily unavailable",
        "at capacity",
    ]) || has_status(&["503", "529"])
    {
        return TurnFailure::ServiceBusy;
    }
    if has(&[
        "connection error",
        "connection lost",
        "connection closed",
        "connection reset",
        "connection refused",
        "connection failed",
        "connection timed out",
        "connection was",
        "lost connection",
        "stream disconnected",
        "disconnected",
        "unable to connect",
        "failed to connect",
        "couldn't connect",
        "could not connect",
        "error sending request",
        "fetch failed",
        "socket hang up",
        "network error",
        "network is",
        "request timed out",
        "reachable",
        "econnreset",
        "econnrefused",
        "econnaborted",
        "enotfound",
        "etimedout",
        "eai_again",
        "epipe",
    ]) {
        return TurnFailure::ConnectionLost;
    }
    TurnFailure::Other
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn errors_get_their_words() {
        for (message, words) in [
            ("API Error: Connection error.", "Connection lost"),
            ("devbox1's exit isn't reachable", "Connection lost"),
            (
                "stream disconnected before completion: error sending request for url",
                "Connection lost",
            ),
            ("Usage limit reached", "Limit reached"),
            ("You've hit your limit · resets 3am", "Limit reached"),
            (
                "API Error: 429 {\"error\":{\"message\":\"slow down\"}}",
                "Limit reached",
            ),
            (
                "API Error: 529 {\"error\":{\"message\":\"Overloaded\"}}",
                "Service busy",
            ),
            (
                "API Error: 401 Invalid bearer token · Please run /login",
                "Login needed",
            ),
            (
                "Internal error: response to `session/prompt` never received: oneshot canceled",
                "Agent stopped",
            ),
            // Not a status, only digits in a longer word.
            ("Internal error (request 14290)", "Turn failed"),
            ("Prompt is too long", "Turn failed"),
        ] {
            assert_eq!(failure_in_words(message).words(), words, "{message}");
        }
    }

    #[test]
    fn the_quota_error_is_a_limit_however_worded() {
        let error = agent_client_protocol::Error::new(QUOTA_EXCEEDED, "Come back later");
        assert_eq!(failed_turn(&error).kind, TurnFailure::LimitReached);
    }
}
