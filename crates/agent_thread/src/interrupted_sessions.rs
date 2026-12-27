//! A session that stays active on the connection although the agent failed to resume it (ACP
//! v2): the agent goes on working in it, so the thread stays with it rather than open a new
//! one, and trying again resumes it on the same connection, as Zed does. What the agent asks
//! meanwhile waits for that. Apart from opening sessions, as it outlasts any one attempt.

use agent_client_protocol::v1::schema as acp;
use agentz_protocol::thread::ConnectionStatus;
use futures::channel::oneshot;

use crate::permissions::{cancel_elicitation, cancel_permission};
use crate::{AgentThread, Incoming, MessageKind};

/// What an interrupted session, or a subagent of it, asked since it couldn't be resumed.
#[derive(Default)]
pub(crate) struct InterruptedSession {
    waiting: Vec<WaitingRequest>,
    next_request: u64,
}

struct WaitingRequest {
    id: u64,
    request: Incoming,
    /// Dropped once it waits no more, which ends the task watching for the agent to cancel it.
    _waits: oneshot::Sender<()>,
}

impl AgentThread {
    /// Whether opening the thread's session resumes one that's active on this connection, as
    /// when the user logged in another way in the middle of a conversation.
    pub(crate) fn resumes_active_session(&self) -> bool {
        self.is_v2()
            && self
                .session
                .as_ref()
                .is_some_and(|open| self.previous_session.as_ref() == Some(&open.session_id))
    }

    /// Whether the agent's work in the session is the thread's: it's ready, or the agent couldn't
    /// resume it and works on in it. Without that, an agent update or the server's stop of idle
    /// agents would end the agent in the middle of it.
    pub(crate) fn follows_work(&self) -> bool {
        self.view.state.status == ConnectionStatus::Ready || self.interrupted_session.is_some()
    }

    /// The agent failed to resume `session`. What it sends from here on is live again, and
    /// comes before the error reaches the thread.
    pub(crate) fn resume_failed(&mut self, session: &str) {
        if !self.resumes_active_session() || !self.is_own_session(session) {
            return;
        }
        log::warn!(
            "{} couldn't resume session {session}, which stays active",
            self.view.state.agent_name
        );
        self.interrupted_session.get_or_insert_default();
        self.dropping_replay = false;
        self.opening_session = false;
        if let Some((state, background)) = self.opening_states.remove(session) {
            self.agent_state_reported(session.to_string(), state, background);
        }
    }

    /// Keeps a request of an interrupted session, or of its subagents, until it's resumed.
    /// Gives back anything else.
    pub(crate) fn hold_until_resumed(&mut self, incoming: Incoming) -> Option<Incoming> {
        let Some(interrupted) = &mut self.interrupted_session else {
            return Some(incoming);
        };
        let cancellation = match &incoming {
            Incoming::Permission(_, responder) => responder.cancellation(),
            Incoming::Elicitation(request, responder)
                if matches!(request.scope(), acp::ElicitationScope::Session(_)) =>
            {
                responder.cancellation()
            }
            _ => return Some(incoming),
        };
        let id = interrupted.next_request;
        interrupted.next_request += 1;
        let (waits, waits_no_more) = oneshot::channel::<()>();
        interrupted.waiting.push(WaitingRequest {
            id,
            request: incoming,
            _waits: waits,
        });
        let sender = self.sender();
        self.spawn_task(async move {
            let cancelled = std::pin::pin!(cancellation.cancelled());
            if let futures::future::Either::Left(_) =
                futures::future::select(cancelled, waits_no_more).await
            {
                sender.send(MessageKind::WaitingRequestCancelled(id)).ok();
            }
        });
        None
    }

    /// The agent called off a request that waits. Dropped, it's answered as cancelled.
    pub(crate) fn waiting_request_cancelled(&mut self, id: u64) {
        if let Some(interrupted) = &mut self.interrupted_session {
            interrupted.waiting.retain(|waiting| waiting.id != id);
        }
    }

    /// The session is resumed: what it asked meanwhile is shown.
    pub(crate) fn show_waiting_requests(&mut self) {
        let Some(interrupted) = self.interrupted_session.take() else {
            return;
        };
        for waiting in interrupted.waiting {
            self.handle_incoming(waiting.request);
        }
    }

    /// Cancels the waiting requests that match, as those shown are once the turn they're for is
    /// stopped or over: shown later, they'd ask about work that ended, and an agent may wait for
    /// each answer before it stops.
    pub(crate) fn cancel_waiting_requests(&mut self, matches: impl Fn(&Incoming) -> bool) {
        let Some(interrupted) = &mut self.interrupted_session else {
            return;
        };
        let (cancel, keep): (Vec<_>, Vec<_>) = std::mem::take(&mut interrupted.waiting)
            .into_iter()
            .partition(|waiting| matches(&waiting.request));
        interrupted.waiting = keep;
        for waiting in cancel {
            match waiting.request {
                Incoming::Permission(_, responder) => cancel_permission(responder),
                Incoming::Elicitation(_, responder) => cancel_elicitation(responder),
                Incoming::Notification(_) => {}
            }
        }
    }

    /// The agent stops, or the session is gone: no one will see what it asked.
    pub(crate) fn forget_interrupted_session(&mut self) {
        self.cancel_waiting_requests(|_| true);
        self.interrupted_session = None;
    }
}
