//! What a thread on its way to another machine, and the copy that stayed of one that went, no
//! longer take. The queue, the agents' messages and the limits' waits look at
//! [`projects::Thread::is_moving`] and [`projects::Thread::has_moved`] themselves.

use agentz_protocol::{ConnectionId, Request};
use projects::ThreadId;

use super::super::Server;

impl Server {
    /// Why the thread takes nothing: it's moving to another machine, went on there, or came
    /// from one a moment ago.
    pub(in crate::server) fn shut_by_move(&self, thread_id: ThreadId) -> Option<String> {
        if self.is_being_saved(thread_id) {
            return Some("The thread is still arriving. Try again in a moment.".into());
        }
        let thread = self.projects.thread(thread_id)?;
        if let Some((machine, _)) = thread.moved_to() {
            return Some(format!("This thread goes on on {}.", machine.label));
        }
        let moving = thread.moving_to.as_ref().filter(|_| thread.is_moving())?;
        Some(format!("The thread is moving to {}.", moving.machine.label))
    }

    /// Why a request that would change a thread isn't taken: its state was sent already, and
    /// the change would be lost.
    pub(in crate::server) fn refused_for_move(&self, request: &Request) -> Option<String> {
        if let Some(thread_id) = changes_thread(request)
            && let Some(reason) = self.shut_by_move(thread_id)
        {
            return Some(reason);
        }
        if let Request::MergeBack(fork) = request {
            let source = self.projects.thread(*fork)?.forked_from?.thread;
            return self
                .shut_by_move(source)
                .map(|reason| reason.replacen("This thread", "That thread", 1));
        }
        // The copy that stayed can be put away, and one still on its way can't.
        let arranged = arranges_thread(request)?;
        self.projects
            .thread(arranged)
            .is_some_and(|thread| thread.is_moving())
            .then(|| self.shut_by_move(arranged))
            .flatten()
    }
}

/// The threads a request changes, or whose agent or checkout it does. What only messages one
/// asks [`Server::ensure_takes_messages`].
fn changes_thread(request: &Request) -> Option<ThreadId> {
    match request {
        Request::EditMessage { thread_id, .. }
        | Request::RestoreCheckpoint { thread_id, .. }
        | Request::UndoRevert { thread_id, .. }
        | Request::ForkThread { thread_id, .. }
        | Request::ForkSubchat { thread_id, .. }
        | Request::SwitchAgent { thread_id, .. }
        | Request::SwitchBranch { thread_id, .. }
        | Request::GitCommit { thread_id, .. }
        | Request::GitPush { thread_id }
        | Request::ContinueAtReset { thread_id, .. }
        | Request::PlanWorkspace { thread_id, .. }
        | Request::MergeBack(thread_id)
        | Request::RetryWorkspaceSetup(thread_id)
        | Request::UseLocal(thread_id)
        | Request::RegenerateTitle(thread_id)
        | Request::StartTerminal(thread_id) => Some(*thread_id),
        Request::SetConfigOption { connection, .. }
        | Request::SetMode { connection, .. }
        | Request::ClearPlan(connection)
        | Request::DropHandoff { connection, .. }
        | Request::Authenticate { connection, .. }
        | Request::TerminalLogin { connection, .. }
        | Request::Reauthenticate(connection)
        | Request::Logout(connection)
        | Request::RetrySession(connection)
        | Request::RetryMessage(connection)
        | Request::Reload(connection)
        | Request::AnswerSecretRequest { connection, .. }
        | Request::SaveMessageSecret { connection, .. } => match connection {
            ConnectionId::Thread(thread_id) => Some(*thread_id),
            ConnectionId::LoginSession(_) => None,
        },
        _ => None,
    }
}

/// The thread a request renames, puts away or places.
fn arranges_thread(request: &Request) -> Option<ThreadId> {
    match request {
        Request::RenameThread { thread_id, .. }
        | Request::ArchiveThread(thread_id)
        | Request::PinThread { thread_id, .. }
        | Request::UnpinThread(thread_id)
        | Request::SnoozeThread { thread_id, .. }
        | Request::KeepSnoozed(thread_id)
        | Request::WakeThread(thread_id)
        | Request::DeleteThread(thread_id) => Some(*thread_id),
        _ => None,
    }
}
